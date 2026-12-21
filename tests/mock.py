import tempfile
home=tempfile.TemporaryDirectory()
import json,os,threading,subprocess,http.server
class Mock(http.server.BaseHTTPRequestHandler):
 def do_GET(self):
  assert self.path=='/models'
  self.send_response(200)
  self.end_headers()
  self.wfile.write(b'{"data":[{"id":"example"},{"id":"preferred","is_default":true}]}')
 def do_POST(self):
  body=json.loads(self.rfile.read(int(self.headers['content-length'])))
  assert body['model']=='preferred'
  msg=body['messages'][-1]
  self.send_response(200)
  self.send_header('Content-Type','text/event-stream')
  self.end_headers()
  def send(d):
   self.wfile.write(('data: '+json.dumps({'choices':[{'delta':d}]})+'\n\n').encode())
  if msg['role']=='user':
   args=json.dumps({'command':'echo "${MODEL_API_KEY-unset}"; yes x | head -20000'})
   for i,s in enumerate([args[:6],args[6:]]):
    send({'tool_calls':[{'index':0,'id':'call' if not i else '', 'function':{'name':'bash' if not i else '', 'arguments':s}}]})
  else:
   assert msg['tool_call_id']=='call' and 'unset' in msg['content'] and 'truncated' in msg['content']
   send({'content':'passed'})
  self.wfile.write(b'data: [DONE]\n\n')
server=http.server.HTTPServer(('127.0.0.1',0),Mock)
threading.Thread(target=server.serve_forever,daemon=True).start()
for binary in ['sw','shaw']:
 r=subprocess.run([f'target/release/{binary}','--base-url',f'http://127.0.0.1:{server.server_port}','-p','test'],env=dict(os.environ,MODEL_API_KEY='fake',HOME=home.name),capture_output=True,text=True,timeout=10)
 assert r.returncode == 0 and r.stdout.strip()=='passed',r
