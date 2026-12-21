"""Terminal session and queue tests with an isolated HOME and local provider."""
import base64
import http.server
import json
import os
import pty
import select
import sqlite3
import subprocess
import tempfile
import termios
import threading
import time
from pathlib import Path

seen = []
release = threading.Event()


class Mock(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"data":[{"id":"example","context_length":8192,"input_modalities":["text","image"]},{"id":"plain","input_modalities":["text"]}]}')

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["content-length"])))
        seen.append(request["messages"])
        content = seen[-1][-1]["content"]
        prompt = (content[0]["text"] if isinstance(content,list) else content).split("\n")[0]
        if prompt.startswith("wait"):
            release.wait(10)
        self.send_response(200)
        self.end_headers()
        usage = dict(prompt_tokens=100, completion_tokens=20, total_tokens=120,
                     prompt_tokens_details={"cached_tokens": 40},
                     completion_tokens_details={"reasoning_tokens": 5},cost=.125)
        data = dict(choices=[dict(delta=dict(content="done_"+prompt))],usage=usage)
        try:
            self.wfile.write(b"data: "+json.dumps(data).encode()+b"\n\ndata: [DONE]\n\n")
        except OSError:
            pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Mock)
threading.Thread(target=server.serve_forever, daemon=True).start()
root = tempfile.TemporaryDirectory()
url = f"http://127.0.0.1:{server.server_port}"
env = dict(os.environ, HOME=root.name, MODEL_API_KEY="test-only-key")
db = Path(root.name)/".config/shaw/sessions.sqlite3"


def start(*args):
    global proc, master, slave
    master, slave = pty.openpty()
    termios.tcsetwinsize(slave, (32, 110))
    proc = subprocess.Popen([os.path.abspath("target/release/sw"),"--base-url",url,*args],
                            cwd=root.name,env=env,stdin=slave,stdout=slave,stderr=slave)


def stop():
    proc.kill()
    proc.wait()
    os.close(master)
    os.close(slave)


def expect(keys, text):
    os.write(master, keys)
    out = b""
    until = time.monotonic()+4
    while time.monotonic()<until:
        if select.select([master],[],[],.1)[0]:
            chunk=os.read(master,16384)
            if b"\x1b[6n" in chunk:
                os.write(master,b"\x1b[1;1R")
            out+=chunk
            if text in out:
                return
    raise AssertionError((text,out[:350]))


def count(n):
    for _ in range(100):
        if len(seen)>=n:
            return
        time.sleep(.02)
    raise AssertionError(len(seen))


start()
try:
    expect(b"",b"ready")
    expect(b"wait1\r",b"working")
    count(1)
    expect(b"late\t", b"late")
    expect(b"second\t", b"second")
    expect(b"\x1b[A", b"second")
    expect(b"\x15\x1b[A", b"late")
    expect(b"r\t", b"later")
    assert len(seen)==1
    expect(b"now\r",b"done_now")
    count(3)
    assert seen[1][-1]["content"].startswith("now\n")
    assert seen[2][-1]["content"].startswith("later\n")
    expect(b"",b"done_later")
    release.set()
    expect(b"/usage\r", b"$0.25000")
    expect(b"\x1b",b"ready")
    expect(b"/status\r",b"configured")
    expect(b"\x1b",b"ready")
    expect(b"/rename project\r", b"Renamed")
    expect(b"/fork branch\r", b"Forked")
    expect(b"continue\r", b"done_continue")
    stop()
    start("-c")
    expect(b"", b"branch")
    expect(b"resume\r",b"done_resume")
    assert any(m["content"]=="done_continue" for m in seen[-1])
    expect(b"/new\r",b"New session")
    expect(b"/resume\r",b"Resume session")
    expect(b"project\r",b"Resumed")
    release.clear()
    expect(b"wait2\r",b"working")
    count(6)
    stop()
    start("-c")
    expect(b"",b"wait2")
    assert len(seen)==6
    expect(b"\x15first\x1b[13;2usecond\x1b[200~\r\nthird\x1b[201~", b"third")
    assert len(seen)==6
    expect(b"\x1b[D!\r",b"done_first")
    assert seen[-1][-1]["content"].startswith("first\nsecond\nthir!d\n")
    expect(b"!printf hello\x1b[200~\n touch paste-sentinel\n\x1b[201~", b"paste-sentinel")
    os.write(master,b"\x15")
    skill = Path(root.name)/".agents/skills/example"
    skill.mkdir(parents=True)
    (skill/"SKILL.md").write_text("only-selected-skill")
    (Path(root.name)/"AGENTS.md").write_text("local-guidance")
    expect(b"/skills\r", b"SKILL.md")
    assert not (Path(root.name)/"paste-sentinel").exists()
    expect(b"/skills example test\r", b"done_/skills")
    assert "only-selected-skill" in seen[-1][0]["content"]
    expect(b"fresh\r",b"done_fresh")
    assert "local-guidance" in seen[-1][0]["content"]
    assert "only-selected-skill" not in str(seen[-1])
    png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
    (Path(root.name)/"test image.png").write_bytes(base64.b64decode(png))
    expect(b"/image test image.png\r", b"[Image 1]")
    expect(b"/image test image.png\r", b"[Image 2]")
    expect(b"describe\r", b"done_describe")
    parts = seen[-1][-1]["content"]
    assert len(parts)==3 and parts[0]["text"].startswith("describe")
    assert parts[1]["image_url"]["url"] == "data:image/png;base64,"+png
    expect(b"after\r",b"done_after")
    assert png not in str(seen[-1])
    assert png.encode() not in db.read_bytes()
    expect(b"/model plain\r", b"/model:")
    expect(b"/image test image.png\r", b"[Image 1]")
    expect(b"blocked\r", b"does not accept images")
    assert len(seen)==11
    assert db.stat().st_mode & 0o777==0o600
    assert b"test-only-key" not in db.read_bytes()
    with sqlite3.connect(db) as con:
        assert con.execute("SELECT count(*) FROM sessions").fetchone()==(2,)
finally:
    release.set()
    stop()
    server.shutdown()
    root.cleanup()
