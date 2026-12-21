"""Exercise P0 from the CLI with scripted, offline provider responses."""
import http.server
import json
import os
import subprocess
import tempfile
import threading

calls = []
usage = {"total_tokens": 50, "prompt_tokens": 40, "completion_tokens": 10,
         "prompt_tokens_details": {"cached_tokens": 20}, "cost": 0.002}


class Runtime(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"data":[{"id":"test","context_length":8192}]}')

    def do_POST(self):
        req = json.loads(self.rfile.read(int(self.headers["content-length"])))
        msgs = req["messages"]
        step = len(calls)
        calls.append(req)
        if step == 3:
            self.send_response(400)
            self.end_headers()
            self.wfile.write(b'{"error":{"code":"context_length_exceeded"}}')
            return
        self.send_response(200)
        self.end_headers()
        commands = [
            {"command": "printf '%04000d' 1", "timeout_seconds": 2},
            {"compact": "Number one was printed."},
            {"command": "printf '%04000d' 2"},
        ]
        if step < 3:
            delta = {"tool_calls": [{"index": 0, "id": str(step), "type": "function",
                     "function": {"name": "bash", "arguments": json.dumps(commands[step])}}]}
        elif step == 4:
            delta = {"content": "internal_checkpoint"}
        else:
            delta = {"content": "success"}
        event = {"choices": [{"delta": delta}], "usage": usage}
        self.wfile.write(b"data: "+json.dumps(event).encode()+b"\n\ndata: [DONE]\n\n")


server = http.server.HTTPServer(("127.0.0.1", 0), Runtime)
threading.Thread(target=server.serve_forever, daemon=True).start()
with tempfile.TemporaryDirectory() as home:
    result = subprocess.run(
        [os.path.abspath("target/release/sw"), "--base-url",
         f"http://127.0.0.1:{server.server_port}", "-p", "exercise"],
        cwd=home, env=dict(os.environ, HOME=home, MODEL_API_KEY="dummy"),
        text=True, capture_output=True, timeout=15)
server.shutdown()
assert result.returncode == 0 and result.stdout.strip() == "success", result
assert len(calls) == 6
assert "tools" not in calls[4]
for i in (0, 1, 2, 3, 5):
    assert [t["function"]["name"] for t in calls[i]["tools"]] == ["bash"]
    assert "/8192 tokens" in calls[i]["messages"][-1]["content"]
assert "cached 20" in calls[1]["messages"][-1]["content"]
assert "$0.00200" in calls[1]["messages"][-1]["content"]
assert "Number one was printed" in json.dumps(calls[2])
assert "0000000000" not in json.dumps(calls[2])
assert "internal_checkpoint" in json.dumps(calls[5])
assert calls[5]["messages"][-1]["tool_call_id"] == "2"
assert calls[5]["messages"][1]["content"] == "exercise"
