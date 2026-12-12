"""Owner-local preflight contracts with synthetic browser records."""

import json
from pathlib import Path
import tempfile
import unittest
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pilot_preflight import AUDITS, PROJECT_HOST, audit_body, baseline


def request(method, url, duration, status=200):
    return {"request": {"method": method, "url": url}, "time": duration, "response": {"status": status}}


class PreflightTest(unittest.TestCase):
    def test_snapshot_audits_reuse_the_exporting_transaction(self):
        for name in AUDITS:
            body = audit_body(name)
            self.assertNotIn("\nCOMMIT;", body)
            self.assertTrue(body.startswith("SET LOCAL"))

    def test_baseline_matches_the_web_and_ignores_unrelated_requests(self):
        web = "http://127.0.0.1:3000"
        api = f"https://{PROJECT_HOST}/rest/v1/tasks"
        requests = [
            request("GET", f"{web}/tasks", 10), request("GET", f"{web}/tasks", 20),
            request("GET", f"{web}/tasks?_rsc=fixture", 100),
            request("POST", api, 8, 201), request("OPTIONS", api, 3, 204),
            request("PATCH", f"{api}?id=eq.fixture", 6, 204),
            request("DELETE", f"{api}?id=eq.fixture", 7, 204),
            request("POST", "https://other.test/rest/v1/tasks", 200),
        ]
        with tempfile.TemporaryDirectory() as scratch:
            capture = Path(scratch) / "web.har"
            capture.write_text(json.dumps({"log": {"entries": requests}}), encoding="utf-8")
            result = baseline(capture, web)
            self.assertEqual(result["read"], {"samples": 2, "medianMs": 15})
            self.assertEqual([item["medianMs"] for item in result.values()], [15, 8, 6, 7])
            capture.write_text(json.dumps({"log": {"entries": requests + [request("PATCH", api, 1, 403)]}}))
            with self.assertRaisesRegex(ValueError, "Failed update"):
                baseline(capture, web)
            capture.write_text(json.dumps({"log": {"entries": [requests[0]]}}))
            with self.assertRaisesRegex(ValueError, "Missing CRUD timings"):
                baseline(capture, web)


if __name__ == "__main__":
    unittest.main()
