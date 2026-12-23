from wsgiref.simple_server import make_server

from api import make_app

make_server("", 8000, make_app()).serve_forever()
