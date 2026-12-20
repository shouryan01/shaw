"""Exercise the installed-style inline UI with a pseudo-terminal and no external API."""
import http.server
import json
import os
import pty
import select
import subprocess
import termios
import threading
import time

requests = []


class Provider(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"data":[{"id":"first"},{"id":"second","reasoning_efforts":["quick","deep"]}]}')

    def do_POST(self):
        requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'data: {"choices":[{"delta":{"content":"finished"}}]}\n\ndata: [DONE]\n\n')


server = http.server.HTTPServer(("127.0.0.1", 0), Provider)
threading.Thread(target=server.serve_forever, daemon=True).start()
master, slave = pty.openpty()
termios.tcsetwinsize(slave, (30, 110))
process = subprocess.Popen(
    ["target/release/sw", "--base-url", f"http://127.0.0.1:{server.server_port}"],
    env=dict(os.environ, MODEL_API_KEY="dummy"),
    stdin=slave, stdout=slave, stderr=slave,
)


def expect(keys, target):
    os.write(master, keys)
    data = b""
    until = time.monotonic() + 4
    while time.monotonic() < until:
        if select.select([master], [], [], .1)[0]:
            chunk = os.read(master, 16384)
            if b"\x1b[6n" in chunk:
                os.write(master, b"\x1b[1;1R")
            data += chunk
            if target in data:
                return
    raise AssertionError((target, data[-300:]))


try:
    expect(b"", b"ready")
    expect(b"/", b"/model")
    expect(b"mo\r", b"Search")
    expect(b"sec", b"quick")
    expect(b"\x1b[C\r", b"effort quick")
    expect(b"/effort\r", b"Set Effort")
    expect(b"\x1b[C\r", b"effort deep")
    expect(b"test\r", b"finished")
    assert requests[0]["model"] == "second"
    assert requests[0]["reasoning_effort"] == "deep"
finally:
    process.terminate()
    process.wait()
    server.shutdown()
