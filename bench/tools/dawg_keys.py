"""Generate identical real and suffix-heavy comparison fixtures, no user text."""
import sys,os,struct,mmap,random,functools
from pathlib import Path
out=Path(sys.argv[1]);out.mkdir(parents=True,exist_ok=True)
def save(name, data):
    data=sorted(data);p=out/(name+".bin")
    with p.open("wb") as f:
        f.write(struct.pack("<I",len(data)))
        for k,v in data:f.write(struct.pack("<II",len(k),v));f.write(k)
    print(name,len(data),p.stat().st_size,flush=True)
def synth(n):
    for i in range(n):
        yield f"{i//256:05x}/shared-suffix/{i%256:03x}".encode(),i
for n in (262144,):
    keys=list(synth(n))
    save("synth-constant",((k,0) for k,v in keys))
    save("synth-weighted",((k,(v*2654435761)&0x7fffffff) for k,v in keys))
if len(sys.argv)>2:
    # The .gram is a public Wanxiang model. Sample actual encoded keys and
    # terminal integer weights; preserve byte keys exactly, do not decode.
    f=open(sys.argv[2],"rb");mm=mmap.mmap(f.fileno(),0,access=mmap.ACCESS_READ)
    assert mm[:14]==b"Rime::Grammar/"
    n,rel=struct.unpack_from("<Ii",mm,36);start=40+rel
    a=memoryview(mm)[start:start+n*4].cast("I")
    def offset(x):return (x>>10)<<((x&512)>>6)
    @functools.lru_cache(maxsize=120000)
    def kids(base):
        return [(b,base^b,a[base^b]) for b in range(1,256) if (base^b)<n and a[base^b]&0x800000ff==b]
    rng=random.Random(20261227);samples={};attempts=0;target=100000
    while len(samples)<target and attempts<target*8:
        attempts+=1;base=offset(a[0]);key=bytearray()
        for _ in range(64):
            children=kids(base)
            if not children:break
            b,pos,u=rng.choice(children);key.append(b);base=pos^offset(u)
            if u&256 and base<n and a[base]&0x80000000 and (not kids(base) or rng.random()<0.55):
                samples[bytes(key)]=a[base]&0x7fffffff;break
    save("wanxiang-weighted",samples.items())
    save("wanxiang-constant",((k,0) for k in samples))
