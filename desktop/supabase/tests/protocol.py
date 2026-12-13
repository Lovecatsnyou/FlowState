"""Exercise the prepared SQL against a disposable loopback Supabase stack."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import ssl
import subprocess
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import Request, urlopen
from uuid import UUID, uuid4

origin = os.environ["FLOWSTATE_SYNC_LIVE_URL"]
address = urlsplit(origin)
assert address.scheme == "https" and address.hostname in {"localhost", "127.0.0.1"}
context = ssl.create_default_context(cafile=os.environ["FLOWSTATE_SYNC_LIVE_CA"])
public_key = Path(os.environ["FLOWSTATE_SYNC_LIVE_KEY_FILE"]).read_text().strip()


def request(path, data=None, bearer=None, method=None, expected=200):
    headers = {"apikey": public_key, "Content-Type": "application/json"}
    if bearer is not None:
        headers["Authorization"] = "Bearer " + bearer
    if data is not None:
        data = json.dumps(data).encode()
    message = Request(origin + path, data=data, headers=headers, method=method)
    try:
        with urlopen(message, context=context, timeout=12) as response:
            assert response.status == expected, response.status
            body = response.read()
            return json.loads(body) if body else None
    except HTTPError as error:
        if error.code == expected:
            return None
        raise


def login(suffix):
    path = Path(os.environ[f"FLOWSTATE_SYNC_LIVE_ACCOUNT_{suffix}"])
    session = request("/auth/v1/token?grant_type=password", json.loads(path.read_text()))
    token = session["access_token"]
    subject = request("/auth/v1/user", bearer=token)["id"]
    return token, str(UUID(subject))


def pull(token, cursor=0, size=32):
    return request("/rest/v1/rpc/flowstate_sync_pull_v1",
                   {"protocol": 1, "cursor": cursor, "page_size": size}, token)


def push(token, operation):
    return request("/rest/v1/rpc/flowstate_sync_push_v1", {"request": operation}, token)


def task_operation(entity=None, **changes):
    return {
        "protocol": 1, "kind": "task", "deviceId": str(uuid4()), "operationId": str(uuid4()),
        "entityId": entity or str(uuid4()), "baseVersion": 0,
        "data": {"title": "Изолированный тест", "subject": "Семинар", "deadline": "9999-12-31",
                 "estimatedMinutes": 2147483647, "priority": "Высокий", "status": "pending"},
        **changes,
    }


def ordering(token, subject, socket, database):
    after = pull(token)["highwater"]
    command = ["psql", "-XAtq", "-v", "ON_ERROR_STOP=1", "-h", socket, "-d", database]
    slow_id = str(uuid4())
    slow = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, text=True)
    identity = json.dumps({"sub": subject, "role": "authenticated"})
    try:
        slow.stdin.write(f"""
BEGIN;
SET LOCAL ROLE authenticated;
SELECT set_config('request.jwt.claims', '{identity}', true) IS NOT NULL;
INSERT INTO public.tasks(id,user_id,title,subject,deadline,estimated_minutes,priority,status)
VALUES ('{slow_id}','{subject}','Первая транзакция','Порядок','2099-12-31',25,'Высокий','pending');
SELECT 'ready';
""")
        slow.stdin.flush()
        for line in iter(slow.stdout.readline, ""):
            if line.strip() == "ready":
                break
        else:
            raise RuntimeError("The first writer did not reach its transaction gate")
        next_op = task_operation()
        with ThreadPoolExecutor(max_workers=1) as pool:
            later = pool.submit(push, token, next_op)
            current = pull(token, after)
            assert current["highwater"] == after and not current["changes"]
            slow.stdin.write("COMMIT;\n")
            slow.stdin.close()
            assert later.result(timeout=12)["outcome"] == "applied"
        assert slow.wait(timeout=10) == 0
    finally:
        if slow.poll() is None:
            slow.terminate()
            slow.wait(timeout=5)

    first = pull(token, after, size=1)
    second = pull(token, first["cursor"], size=1)
    assert first["changes"][0]["entityId"] == slow_id
    assert second["changes"][0]["entityId"] == next_op["entityId"]
    assert second["cursor"] == after + 2 == second["highwater"]
    print("Transaction ordering and two single-record pull pages passed")


def main():
    a, user_a = login("A")
    b, user_b = login("B")
    assert user_a != user_b
    cursor = pull(a)["highwater"]
    operation = task_operation()
    entity = operation["entityId"]
    result = push(a, operation)
    assert result["outcome"] == "applied"
    assert result["change"]["version"] == cursor + 1
    assert push(a, operation) == result
    assert push(a, {**operation, "data": {**operation["data"], "title": "Другой запрос"}})["outcome"] == "operation_reused"
    assert push(b, operation)["outcome"] == "rejected"
    assert pull(a, cursor, size=1)["changes"] == [result["change"]]
    request("/rest/v1/rpc/flowstate_sync_pull_v1", {"protocol": 1, "cursor": 0, "page_size": 1},
            public_key, expected=401)
    assert request(f"/rest/v1/tasks?id=eq.{entity}", bearer=b) == []
    request("/rest/v1/tasks", {**operation["data"], "user_id": user_a}, b, expected=400)
    request("/rest/v1/tasks", {"title": "Попытка смены владельца", "user_id": user_a}, b, expected=403)
    assert request(f"/rest/v1/tasks?id=eq.{entity}&select=user_id", bearer=a) == [{"user_id": user_a}]
    request("/rest/v1/journal", bearer=b, expected=404)

    request(f"/rest/v1/tasks?id=eq.{entity}", {"subject": "Изменено веб-версией"},
            a, method="PATCH", expected=204)
    page = pull(a, result["change"]["version"])
    assert page["changes"][0]["data"]["subject"] == "Изменено веб-версией"
    version = page["cursor"]
    request(f"/rest/v1/tasks?id=eq.{entity}", {"estimated_minutes": None},
            a, method="PATCH", expected=204)
    legacy = pull(a, version)["changes"][0]
    assert legacy["incompatible"] and legacy["data"] is None
    assert request(f"/rest/v1/tasks?id=eq.{entity}&select=estimated_minutes",
                   bearer=a) == [{"estimated_minutes": None}]
    assert push(a, task_operation(entity, baseVersion=legacy["version"]))["outcome"] == "conflict"
    request(f"/rest/v1/tasks?id=eq.{entity}", bearer=a, method="DELETE", expected=204)
    deleted = pull(a, legacy["version"])["changes"][0]
    assert deleted["entityId"] == entity and deleted["data"] is None and not deleted["incompatible"]
    assert push(a, task_operation(entity))["outcome"] == "conflict"
    assert all(change["entityId"] != entity for change in pull(b)["changes"])
    print("RPC replay, web updates, legacy data, tombstones and account isolation passed")

    socket = os.environ.get("FLOWSTATE_SYNC_LIVE_PG_SOCKET")
    if socket:
        ordering(a, user_a, socket, os.environ.get("FLOWSTATE_SYNC_LIVE_PG_DATABASE", "postgres"))


if __name__ == "__main__":
    main()
