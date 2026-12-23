import io
import json
import unittest

from api import make_app


class Api(unittest.TestCase):
    def setUp(self):
        self.app = make_app()

    def call(self, method, path, body=None):
        raw = json.dumps(body).encode() if body is not None else b""
        environ = {
            "REQUEST_METHOD": method,
            "PATH_INFO": path,
            "wsgi.input": io.BytesIO(raw),
        }
        if raw:
            environ["CONTENT_LENGTH"] = str(len(raw))
        started = []
        chunks = self.app(
            environ, lambda status, headers: started.append((status, headers))
        )
        payload = b"".join(chunks)
        status, self.headers = started[0]
        return int(status.split()[0]), json.loads(payload) if payload else None

    def test_loan_and_return_update_availability(self):
        self.assertEqual(
            self.call("POST", "/books", {"isbn": "b1", "copies": 1})[0], 201
        )
        self.assertEqual(
            self.call("POST", "/loans", {"member": "m1", "isbn": "b1"})[0], 201
        )
        self.assertEqual(self.call("GET", "/books"), (200, {"b1": 0}))
        self.assertEqual(self.call("DELETE", "/loans/m1/b1"), (204, None))
        self.assertEqual(self.call("GET", "/books"), (200, {"b1": 1}))

    def test_rejected_loan_is_a_conflict(self):
        self.call("POST", "/books", {"isbn": "b1", "copies": 1})
        self.call("POST", "/loans", {"member": "m1", "isbn": "b1"})
        response = self.call("POST", "/loans", {"member": "m2", "isbn": "b1"})
        self.assertEqual(response, (409, {"error": "no_copies"}))

    def test_invalid_payload_is_a_bad_request(self):
        bad_request = (400, {"error": "bad_request"})
        self.assertEqual(self.call("POST", "/books", {"isbn": "b1"}), bad_request)
        self.assertEqual(
            self.call("POST", "/books", {"isbn": "b1", "copies": 0}), bad_request
        )

    def test_unknown_route(self):
        self.assertEqual(self.call("GET", "/nothing"), (404, {"error": "not_found"}))

    def test_responses_are_json(self):
        self.call("GET", "/books")
        self.assertEqual(self.headers, [("Content-Type", "application/json")])
