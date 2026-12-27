# Minimal ONNX reader (protobuf wire format).
import struct, numpy as np
def fields(b):
    i=0;n=len(b)
    def vi():
        nonlocal i
        v=s=0
        while True:
            c=b[i]; i+=1; v|=(c&127)<<s; s+=7
            if c<128: return v
    while i<n:
        k=vi(); f,w=k>>3,k&7
        if w==0: yield f,vi()
        elif w==2: l=vi(); yield f,b[i:i+l]; i+=l
        elif w==5: yield f,b[i:i+4]; i+=4
        elif w==1: yield f,b[i:i+8]; i+=8
sg=lambda v:v-(1<<64) if v>>63 else v
def packed(x):
    if isinstance(x,int): return [sg(x)]
    o=[];v=s=0
    for c in bytes(x):
        v|=(c&127)<<s; s+=7
        if c<128: o.append(sg(v)); v=s=0
    return o
DT={1:np.float32,7:np.int64,6:np.int32,9:np.bool_,11:np.float64,10:np.float16}
def tensor(b):
    dims=[];dt=1;raw=None;name='';fl=[];il=[]
    for f,v in fields(b):
        if f==1: dims+=packed(v)
        elif f==2: dt=v
        elif f==4: fl.append(np.frombuffer(bytes(v),'<f4'))
        elif f in(5,7): il+=packed(v)
        elif f==8: name=bytes(v).decode()
        elif f==9: raw=v
    a=np.frombuffer(raw,DT[dt]) if raw is not None else (np.concatenate(fl) if fl else np.array(il,DT[dt]))
    return name,a.reshape(dims)
def attr(b):
    n='';o=None;ints=[];fls=[]
    for f,v in fields(b):
        if f==1: n=bytes(v).decode()
        elif f==2: o=struct.unpack('<f',v)[0]
        elif f==3: o=sg(v)
        elif f==4: o=bytes(v).decode('utf8','replace')
        elif f==5: o=tensor(v)[1]
        elif f==6: o=Graph(v)
        elif f==7: fls+=list(np.frombuffer(bytes(v),'<f4'))
        elif f==8: ints+=packed(v)
    return n,(ints or fls or o) if o is None else o
class Node:
    def __init__(s,b):
        s.i=[];s.o=[];s.a={};s.op='';s.n=''
        for f,v in fields(b):
            if f==1: s.i.append(bytes(v).decode())
            elif f==2: s.o.append(bytes(v).decode())
            elif f==3: s.n=bytes(v).decode()
            elif f==4: s.op=bytes(v).decode()
            elif f==5: k,x=attr(v); s.a[k]=x
class Graph:
    def __init__(s,b):
        s.nodes=[];s.init={};s.inp=[];s.out=[]
        for f,v in fields(b):
            if f==1: s.nodes.append(Node(v))
            elif f==5: k,a=tensor(v); s.init[k]=a
            elif f in(11,12):
                nm=[bytes(x).decode() for g,x in fields(v) if g==1][0]; (s.inp if f==11 else s.out).append(nm)
def load(p):
    b=memoryview(open(p,'rb').read())
    for f,v in fields(b):
        if f==7: return Graph(v)
