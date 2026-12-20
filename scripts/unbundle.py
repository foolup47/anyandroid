import sys,os
src=sys.argv[1]; out=sys.argv[2] if len(sys.argv)>2 else '.'
cur=None; buf=[]
def flush():
    if cur is None: return
    p=os.path.join(out,cur); os.makedirs(os.path.dirname(p),exist_ok=True)
    t=''.join(buf)
    t=t[:-1] if t.endswith('\n\n') else t
    open(p,'w',newline='', encoding="utf-8").write(t)
for line in open(src,newline='', encoding="utf-8"):
    if line.startswith('#===FILE '):
        flush(); cur=line[9:].strip(); buf=[]
    elif cur is not None: buf.append(line)
flush()
