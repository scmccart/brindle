import json,socket,subprocess,sys,time,os,re,secrets
tok=secrets.token_hex(8)
env=dict(os.environ,COPILOT_CONNECTION_TOKEN=tok)
p=subprocess.Popen(["copilot","--headless","--port","0"],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,env=env,cwd=r"C:\bcap\A")
line=b""
while b"port" not in line: line=p.stdout.readline()
port=int(re.search(rb"port (\d+)",line).group(1)); print("listening",port)
s=socket.create_connection(("127.0.0.1",port)); s.settimeout(20)
log=[]
def send(i,method,params):
    b=json.dumps({"jsonrpc":"2.0","id":i,"method":method,"params":params}).encode()
    s.sendall(b"Content-Length: %d\r\n\r\n"%len(b)+b); log.append((">",method,params))
buf=b""
def recv():
    global buf
    while True:
        m=re.match(rb"Content-Length: (\d+)\r\n\r\n",buf)
        if m:
            n=int(m.group(1)); h=m.end()
            if len(buf)>=h+n:
                body=buf[h:h+n]; buf=buf[h+n:]; return json.loads(body)
        try: d=s.recv(65536)
        except socket.timeout: return None
        if not d: return None
        buf+=d
def call(i,method,params):
    send(i,method,params)
    while True:
        r=recv()
        if r is None: print(method,"-> no reply"); return None
        log.append(("<",r))
        if r.get("id")==i: print(method,"->",json.dumps(r)[:1500]); return r
call(1,"ping",{"message":"hi"})
call(2,"connect",{"token":tok})
call(3,"account.getQuota",{})
call(4,"status.get",{})
call(5,"auth.getStatus",{})
json.dump(log,open(r"C:\bcap\cop-log.json"  # raw log; redact the login/token before committing,"w"),indent=1)
s.close(); subprocess.run(["taskkill","/F","/T","/PID",str(p.pid)],capture_output=True)
