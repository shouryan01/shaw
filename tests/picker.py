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
import tempfile
home = tempfile.TemporaryDirectory()
fetches=[]
accounts=[]

requests = []


class Provider(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        fetches.append(self.headers["Authorization"])
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"data":[{"id":"first"},{"id":"second","reasoning_efforts":["quick","deep"]}]}')

    def do_POST(self):
        accounts.append(self.headers["Authorization"])
        requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.send_response(200)
        self.end_headers()
        body=requests[-1]
        assert [t["function"]["name"] for t in body["tools"]]==["bash"]
        body["messages"][-1]["content"]=body["messages"][-1]["content"].split("\n[shaw session:")[0]
        system=body["messages"][0]["content"]
        if "Only inspect using Bash" in system:
            answer="QUESTION: Which design?\nOPTION: Small (Recommended)\nOPTION: Large\nQUESTION: Which color?\nOPTION: Blue\nOPTION: Red" if "design tree" in system else "# Check changes\nPrivate plan detail"
            if body["messages"][-1]["content"].endswith("Answer: Blue"):
                assert "Answer: Small" in body["messages"][-1]["content"]
                answer="QUESTION: Why blue?"
            if body["messages"][-1]["content"].endswith("Answer: Contrast"):
                answer="# Interview summary\nPrivate interview detail"
            delta={"content":answer}
            if body["messages"][-1]["content"]=="inspect":
                delta={"tool_calls":[{"index":0,"id":"a","function":{"name":"bash","arguments":json.dumps({"command":"touch forbidden"})}}]}
            self.wfile.write(b"data: "+json.dumps({"choices":[{"delta":delta}]}).encode()+b"\n\ndata: [DONE]\n\n")
            return
        self.wfile.write(b'data: {"choices":[{"delta":{"content":"finished"}}]}\n\ndata: [DONE]\n\n')


server = http.server.HTTPServer(("127.0.0.1", 0), Provider)
threading.Thread(target=server.serve_forever, daemon=True).start()
master, slave = pty.openpty()
termios.tcsetwinsize(slave, (30, 110))
process = subprocess.Popen(
    ["target/release/sw", "--base-url", f"http://127.0.0.1:{server.server_port}"],
    env=dict(os.environ, HOME=home.name, MODEL_API_KEY="dummy"),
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
                return data
    raise AssertionError((target, data[-700:]))


try:
    expect(b"", b"ready")
    expect(b"/", b"/model")
    expect(b"mo\r", b"Search")
    expect(b"sec", b"quick")
    expect(b"\r", b"quick")
    expect(b"/effort\r", b"Set Effort")
    expect(b"\x1b[C\r", b"deep")
    expect(b"test\r", b"finished")
    assert fetches==["Bearer dummy"], fetches
    assert requests[0]["model"] == "second"
    assert requests[0]["reasoning_effort"] == "deep"
    with open(os.path.join(home.name, ".config/shaw/model.json")) as f:
        assert json.load(f)["model"] == "second"
    expect(f"/key http://127.0.0.1:{server.server_port} work\r".encode(), b"Paste")
    expect(b"second-key\r",b"Saved")
    expect(b"/model\r", b"Search")
    expect(b"work",b"work")
    expect(b"\r",b"ready")
    expect(b"another\r", b"finished")
    assert accounts == ["Bearer dummy","Bearer second-key"],accounts
    assert len(requests[-1]["messages"])==2
    expect(b"/model second\r", b"/model:")
    expect(b"/model\r", b"Search")
    expect(b"\x1b", b"Cancelled")
    process.terminate()
    process.wait()
    for binary, flags, expected in [
        ("shaw", [], "second"),
        ("sw", ["--model", "first"], "first"),
        ("sw", [], "second"),
    ]:
        subprocess.run(
            [f"target/release/{binary}", *flags, "-p", "restart"],
            env=dict(os.environ, HOME=home.name, MODEL_API_KEY="unrelated"),
            check=True, timeout=5,
        )
        assert requests[-1]["model"] == expected
        assert accounts[-1] == "Bearer second-key"
finally:
    process.terminate()
    process.wait()
    home.cleanup()

with tempfile.TemporaryDirectory() as empty:
    os.close(master)
    os.close(slave)
    master, slave = pty.openpty()
    termios.tcsetwinsize(slave, (30,110))
    process = subprocess.Popen(
        [os.path.abspath("target/release/shaw"), "--base-url", f"http://127.0.0.1:{server.server_port}"],
        cwd=empty,
        env=dict(os.environ, HOME=empty, MODEL_API_KEY=""),
        stdin=slave, stdout=slave, stderr=slave,
    )
    try:
        expect(b"", b"ready")
        expect(b"/jobs\r",b"No jobs")
        expect(b"/context\r",b"cached")
        expect(b"\x1b",b"ready")
        expect(b"!", b"shell")
        expect(b"echo $((78*42))\r", b"3276")
        cleared=expect(b"!clear\r",b"\x1b[2J")
        assert b"exit status" not in cleared and b"$ clear" not in cleared
        expect(b"",b"ready")
        expect(b"draft\x1b[A", b"shell")
        expect(b"\x1b[B", b"draft")
        expect(b"\r", b"Paste")
        expect(b"\x1b", b"draft")
        assert len(fetches)==2 and len(requests)==5
        expect(b"\x15/grill-me\r", b"grill-me")
        expect(b"design\r", b"Paste")
        choices=expect(b"mock-key\r", b"Large")
        assert choices.lower().count(b"(recommended)")==1
        before=len(requests)
        expect(b"\r", b"Blue")
        assert len(requests)==before
        expect(b"\r",b"Why")
        assert len(requests)==before+1
        summary=expect(b"Contrast\r",b"dismiss")
        assert b"Private interview detail" not in summary
        expect(b"\r",b"Private")
        expect(b"\x1b",b"grill-me")
        expect(b"/grill-me\r", b"ready")
        expect(b"inspect\x1b[Z", "◇".encode())
        expect(b"\x1b[Z", b"grill-me")
        expect(b"\x1b[Z", "┃".encode())
        expect(b"\x1b[Z", "◇".encode())
        data=expect(b"\r", b"dismiss")
        assert b"Private plan detail" not in data
        assert not os.path.exists(os.path.join(empty,"forbidden"))
        assert "denied" in requests[-1]["messages"][-1]["content"]
        expect(b"\r",b"Private")
        expect(b"\x1b",b"plan")
        expect(b"/implement\r",b"finished")
        assert "Private plan detail" in requests[-1]["messages"][-1]["content"]
        assert "Only inspect" not in requests[-1]["messages"][0]["content"]
        expect(b"/plans\r", b"Project")
        expect(b"\r", b"Private")
        expect(b"\x1b", b"plan")
        expect(b"/sound\r",b"Notifications")
        expect(b"\r",b"plan")
        assert b"re" in expect(b"\x1b","┃".encode())
        assert open(os.path.join(empty,".config/shaw/sound")).read()=="0"
    finally:
        process.terminate()
        process.wait()
        server.shutdown()
