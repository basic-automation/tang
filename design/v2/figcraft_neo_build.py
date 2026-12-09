import json,os,subprocess,sys,time,base64
D=os.environ["FIGCRAFT_ROOT"]  # a folder the FigCraft flatpak can read and write
p=subprocess.Popen(["flatpak","run","--command=figcraft-cli","ai.storyteller.figcraft","mcp","--headless","--automation-read-root",D,"--automation-write-root",D,"--automation-allow-server",os.environ["FIGCRAFT_SERVER"],"--timeout","300"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True)
i=0
def rpc(m,pa=None):
    global i;i+=1
    p.stdin.write(json.dumps({"jsonrpc":"2.0","id":i,"method":m,"params":pa or {}})+"\n");p.stdin.flush()
    while True:
        l=json.loads(p.stdout.readline())
        if l.get("id")==i: return l
def tool(n,a):
    r=rpc("tools/call",{"name":n,"arguments":a})
    res=r.get("result",{})
    if res.get("isError") or "error" in r: print("ERR",n,json.dumps(r)[:600]); return None
    return res
def cmd(c,pa={}):
    r=tool("run_command",{"command":c,"params":pa})
    return json.loads(r["content"][0]["text"]) if r else None
rpc("initialize",{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"c","version":"1"}})
p.stdin.write(json.dumps({"jsonrpc":"2.0","method":"notifications/initialized"})+"\n");p.stdin.flush()
print(cmd("collab.join",{"link":os.environ["FIGCRAFT_JOIN_LINK"]}))
for _ in range(30):
    pe=cmd("collab.peers"); 
    if pe and pe.get("status")=="live": break
    time.sleep(1)
print("peers",json.dumps(pe)[:300])
pg=[x for x in cmd("page.list") if x["name"]=="Neumorphic home (POC)"][0]
cmd("page.select",{"id":pg["id"]})
doc=json.loads(tool("inspect_document",{"fields":["name"]})["content"][0]["text"])
print(list(doc.keys()))
cur=[x for x in doc["pages"] if x.get("id")==pg["id"] or x.get("current")]
print(json.dumps(cur)[:300])
ids=[c["id"] for x in cur[:1] for c in x.get("children",[])]
print("deleting",ids)
if ids: print(cmd("edit.delete",{"ids":ids}))
for c in (tool("inspect_document",{"fields":[]}) and []): pass

def raised(dark,light,d=8,r=16): return [{"type":"dropShadow","color":dark,"offset":[d,d],"radius":r},{"type":"dropShadow","color":light,"offset":[-d,-d],"radius":r}]
def inset(dark,light,d=5,r=10): return [{"type":"innerShadow","color":dark,"offset":[d,d],"radius":r},{"type":"innerShadow","color":light,"offset":[-d,-d],"radius":r}]
def T(s,x,y,size,col,style="Regular",fam="Inter",**k): return dict(type="text",characters=s,x=x,y=y,fontSize=size,fontFamily=fam,fontStyle=style,fills=[col],**k)
ICON={
"Calendar":"M3 6h18v15H3z M3 10h18 M8 3v4 M16 3v4",
"Clock":"M12 3a9 9 0 1 0 0.01 0 M12 7v5l3 2",
"Maps":"M3 6l6-3 6 3 6-3v15l-6 3-6-3-6 3z M9 3v15 M15 6v15",
"Music":"M9 18V5l12-2v13 M9 18a3 3 0 1 1-6 0 3 3 0 1 1 6 0 M21 16a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
"Photos":"M3 3h18v18H3z M21 15l-5-5L5 21 M9 7a1.5 1.5 0 1 1-0.01 0",
"Mail":"M2 5h20v14H2z M2 6l10 7 10-7",
"Weather":"M12 8a4 4 0 1 0 0.01 0 M12 2v2 M12 20v2 M4.9 4.9l1.4 1.4 M17.7 17.7l1.4 1.4 M2 12h2 M20 12h2 M4.9 19.1l1.4-1.4 M17.7 6.3l1.4-1.4",
"Settings":"M4 21v-7 M4 10V3 M12 21v-9 M12 8V3 M20 21v-5 M20 12V3 M1 14h6 M9 8h6 M17 16h6",
"Phone":"M22 16.9v3a2 2 0 0 1-2.2 2 19.8 19.8 0 0 1-8.6-3.1 19.5 19.5 0 0 1-6-6A19.8 19.8 0 0 1 2.1 4.2 2 2 0 0 1 4.1 2h3a2 2 0 0 1 2 1.7c.1.9.4 1.8.7 2.7a2 2 0 0 1-.5 2.1L8 9.8a16 16 0 0 0 6 6l1.3-1.3a2 2 0 0 1 2.1-.4c.9.3 1.8.6 2.7.7a2 2 0 0 1 1.7 2z",
"Messages":"M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z",
"Camera":"M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z M12 9a4 4 0 1 0 0.01 0",
"Browser":"M12 2a10 10 0 1 0 0.01 0 M2 12h20 M12 2a15 15 0 0 1 0 20 15 15 0 0 1 0-20",
}
def ic(name,x,y,col): return dict(type="vector",name=name,path=ICON[name],closed=False,x=x,y=y,width=24,height=24,fills=[],strokes=[col],strokeWeight=2,strokeCap="ROUND")
def phone(name,X,th,glass):
    bg,dk,lt,tx,dim,acc,blob2=th
    R=lambda **k: dict(type="rectangle",fills=[bg],**k)
    kids=[
      T("9:41",28,18,15,tx,"Semi Bold"), T("● ● ▮",320,18,12,dim),
      T("Tang",28,52,58,tx,"Regular","Shrikhand",effects=raised(dk,lt,4,6)),
      R(x=24,y=150,width=342,height=92,cornerRadius=24,effects=raised(dk,lt,8,18)),
      T("LOWDOWN",44,168,11,dim,"Bold",letterSpacing=1.5),
      T("Sunny 18° · standup at 10:00",44,189,17,tx,"Semi Bold"),
      T("2 reminders · rain after 4 pm",44,213,13,dim),
      dict(type="ellipse",x=318,y=180,width=32,height=32,fills=[acc],effects=raised(dk,lt,4,8)),
    ]
    apps=["Calendar","Clock","Maps","Music","Photos","Mail","Weather","Settings"]
    for n,a in enumerate(apps):
        x=34+(n%4)*84; y=472+(n//4)*94
        kids.append(R(x=x,y=y,width=60,height=60,cornerRadius=18,effects=raised(dk,lt,6,12)))
        kids.append(ic(a,x+18,y+18,acc if n==0 else dim))
        kids.append(T(a,x-10,y+66,11,dim,"Medium",width=80,textAlign="CENTER",textAutoResize="HEIGHT"))
    for n in range(3): kids.append(dict(type="ellipse",x=177+n*14,y=666,width=8,height=8,fills=[acc if n==1 else dim]))
    # colour behind the glass, so it has something to bend and blur
    # colour behind the glass, clipped to the dock's shape so none spills past it
    kids.append(dict(type="frame",name="Dock glow",x=22,y=686,width=346,height=78,cornerRadius=39,clip=True,fills=[],children=[
           dict(type="ellipse",x=-32,y=-36,width=190,height=140,fills=[{"type":"radialGradient","stops":[acc,acc+"00"]}],opacity=0.95),
           dict(type="ellipse",x=128,y=-14,width=120,height=90,fills=[{"type":"radialGradient","stops":["#FFB86B","#FFB86B00"]}],opacity=0.9),
           dict(type="ellipse",x=208,y=-46,width=180,height=150,fills=[{"type":"radialGradient","stops":[blob2,blob2+"00"]}],opacity=0.95)]))
    gf,gs,gt=glass
    rim={"type":"linearGradient","stops":["#FFFFFFF0","#FFFFFF10","#FFFFFF60"],"from":[0,0],"to":[1,1]}
    def gl(r): return [{"type":"glass","lightAngle":-45,"lightIntensity":85,"refraction":100,"depth":34,"dispersion":55,"frost":r,"splay":20},
                       {"type":"innerShadow","color":"#FFFFFF55","offset":[0,0],"radius":18},
                       {"type":"innerShadow","color":"#FFFFFFAA","offset":[0,1.5],"radius":1},
                       {"type":"dropShadow","color":"#00000030","offset":[0,14],"radius":28}]
    kids.append(dict(type="rectangle",name="Dock (glass)",x=22,y=686,width=346,height=78,cornerRadius=39,fills=[gf],strokes=[rim],strokeWeight=2,effects=gl(4)))
    for n,a in enumerate(["Phone","Messages","Camera","Browser"]):
        x=46+n*82
        kids.append(dict(type="ellipse",name=a+" (glass)",x=x,y=697,width=56,height=56,fills=[gt],strokes=[rim],strokeWeight=1,effects=gl(2)[:3]))
        kids.append(ic(a,x+16,713,tx))
    kids+= [R(x=24,y=780,width=342,height=48,cornerRadius=24,effects=inset(dk,lt,5,10)),
      T("Do that thang…",48,794,15,dim,"Medium"),
      dict(type="ellipse",x=324,y=784,width=40,height=40,fills=[acc],effects=raised(dk,lt,3,6)),
      T("T9",334,795,13,bg,"Bold")]
    return dict(type="frame",name=name,x=X,y=0,width=390,height=844,cornerRadius=44,clip=True,fills=[bg],children=kids)
light=("#F5F2E8","#D2CBB4","#FFFFFF","#28351A","#6E7560","#5E8A2C","#E8C93A")
dark=("#1F2518","#13170E","#2C3422","#F0EBD8","#9AA08A","#E8CF4A","#7FAE45")
GL=("#FFFFFF33","","#FFFFFF26"); GD=("#FFFFFF12","","#FFFFFF0D")
TOP={"type","name","x","y","width","height","children","characters","path","closed"}
def fix(n):
    o={k:v for k,v in n.items() if k in TOP and k!="characters"}
    if "characters" in n: o["text"]=n["characters"]
    pr={k:v for k,v in n.items() if k not in TOP}
    if pr: o["props"]=pr
    if "children" in n: o["children"]=[fix(c) for c in n["children"]]
    return o
old=[c["id"] for c in json.loads(tool("inspect_document",{"fields":["name"]})["content"][0]["text"])["page"]["children"]] if False else None
for nm,X,th,g in [("Tang Light · neumorphic",0,light,GL),("Tang Dark · neumorphic",470,dark,GD)]:
    r=tool("create_node",{**fix(phone(nm,X,th,g)),"fields":[]})
    fid=json.loads(r["content"][0]["text"])["id"]
    print(cmd("image.place",{"path":D+("/wall-light.jpg" if X==0 else "/wall-dark.jpg"),"target":fid,"mode":"fill"})); print(nm, bool(r))
r=tool("screenshot",{"maxSize":1400})
if r:
  for c in r["content"]:
    if c["type"]=="image": open(sys.argv[1],"wb").write(base64.b64decode(c["data"]))
print(cmd("collab.peers").get("status"))
time.sleep(3)
