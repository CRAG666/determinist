import json
from collections.abc import Callable, Iterable
from typing import Any
from wsgiref.types import WSGIEnvironment

from library import Library, Rejected, add_book, give_back, loan

StartResponse = Callable[[str, list[tuple[str, str]]], object]
Application = Callable[[WSGIEnvironment, StartResponse], Iterable[bytes]]

STATUS_LINES = {
    200: "200 OK",
    201: "201 Created",
    204: "204 No Content",
    400: "400 Bad Request",
    404: "404 Not Found",
    409: "409 Conflict",
}


def make_app() -> Application:
    library = Library()

    def route(
        method: str, path: list[str], body: dict[str, Any]
    ) -> tuple[int, dict[str, Any]]:
        nonlocal library
        match method, path:
            case "GET", ["books"]:
                return 200, library.available
            case "POST", ["books"]:
                if type(body["copies"]) is not int or body["copies"] < 1:
                    raise ValueError
                library = add_book(library, str(body["isbn"]), body["copies"])
                return 201, {}
            case "POST", ["loans"]:
                library = loan(library, str(body["member"]), str(body["isbn"]))
                return 201, {}
            case "DELETE", ["loans", member, isbn]:
                library = give_back(library, member, isbn)
                return 204, {}
            case _:
                return 404, {"error": "not_found"}

    def app(environ: WSGIEnvironment, start_response: StartResponse) -> Iterable[bytes]:
        path = environ["PATH_INFO"].split("/")[1:]
        length = int(environ.get("CONTENT_LENGTH") or 0)
        try:
            body: dict[str, Any] = (
                json.loads(environ["wsgi.input"].read(length)) if length else {}
            )
            status, payload = route(environ["REQUEST_METHOD"], path, body)
        except Rejected as rejection:
            status, payload = 409, {"error": str(rejection)}
        except (KeyError, TypeError, ValueError):
            status, payload = 400, {"error": "bad_request"}
        start_response(STATUS_LINES[status], [("Content-Type", "application/json")])
        return [] if status == 204 else [json.dumps(payload).encode()]

    return app
