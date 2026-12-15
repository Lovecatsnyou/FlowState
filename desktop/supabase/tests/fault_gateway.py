"""A loopback HTTPS gateway for isolated Auth/PostgREST tests.

Set FLOWSTATE_SYNC_LIVE_FAULT_DIR to a private fixture directory containing
gateway.pem, gateway.key and public-key. Do not expose this service externally.
"""
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import ssl
import time
from urllib.parse import urlsplit

directory = Path(os.environ["FLOWSTATE_SYNC_LIVE_FAULT_DIR"])
public_key = (directory / "public-key").read_text().strip()


def consume(name):
    try:
        (directory / name).unlink()
    except FileNotFoundError:
        return False
    return True


class Gateway(BaseHTTPRequestHandler):
    def log_message(self, _format, *_args):
        return

    def forward(self):
        if self.headers.get("apikey", "") != public_key:
            self.send_error(401)
            return
        path = urlsplit(self.path)
        prefixes = (("/auth/v1/", "FLOW35_AUTH_PORT"), ("/rest/v1/", "FLOW35_REST_PORT"))
        for prefix, variable in prefixes:
            if path.path.startswith(prefix):
                break
        else:
            self.send_error(404)
            return
        backend_path = "/" + path.path[len(prefix):]
        if path.query:
            backend_path += "?" + path.query
        length = int(self.headers.get("Content-Length", "0"))
        if length > 2_000_000:
            self.send_error(413)
            return
        body = self.rfile.read(length) if length else None
        headers = {key: value for key, value in self.headers.items()
                   if key.lower() not in ("connection", "host", "accept-encoding")}
        if path.path == "/auth/v1/logout" and consume("drop-next-logout"):
            self.close_connection = True
            return
        push = path.path.endswith("/flowstate_sync_push_v1")
        pull = path.path.endswith("/flowstate_sync_pull_v1")
        if pull and consume("unauthorized-next-pull"):
            self.send_error(401)
            return
        if push and consume("deny-next-push"):
            self.send_error(403)
            return
        if push and consume("throttle-next-push"):
            self.send_response(429)
            self.send_header("Retry-After", "2")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if pull and consume("timeout-next-pull"):
            self.send_response(408)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if pull and consume("bad-next-pull"):
            result = b'{"protocol":1,"outcome":"ok"}'
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(result)))
            self.end_headers()
            self.wfile.write(result)
            return

        backend = http.client.HTTPConnection("127.0.0.1", int(os.environ[variable]), timeout=20)
        try:
            backend.request(self.command, backend_path, body, headers)
            response = backend.getresponse()
            result = response.read()
            if push and response.status == 200 and consume("drop-next-push"):
                self.close_connection = True
                return
            if push and response.status == 200 and consume("pause-next-push"):
                (directory / "push-paused").touch()
                try:
                    deadline = time.monotonic() + 10
                    while time.monotonic() < deadline and not consume("release-push"):
                        time.sleep(0.025)
                finally:
                    consume("push-paused")
            self.send_response(response.status)
            for key, value in response.getheaders():
                if key.lower() not in ("connection", "transfer-encoding", "content-length", "date", "server"):
                    self.send_header(key, value)
            self.send_header("Content-Length", str(len(result)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(result)
        except (OSError, http.client.HTTPException):
            self.close_connection = True
        finally:
            backend.close()

    do_GET = do_POST = do_PATCH = do_DELETE = do_HEAD = do_PUT = forward


if __name__ == "__main__":
    server = ThreadingHTTPServer(("127.0.0.1", int(os.environ["FLOW35_TLS_PORT"])), Gateway)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(directory / "gateway.pem", directory / "gateway.key")
    server.socket = context.wrap_socket(server.socket, server_side=True)
    server.serve_forever()
