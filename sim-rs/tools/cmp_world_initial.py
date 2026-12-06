#!/usr/bin/env python3
"""cmp_world_initial.py <grid dir from `mcsim survsite --dump DIR`> <trace dir, e.g. /work/tr/j0a> [states.tsv]

(survival) Compares the sim's set-up world (the grid area after SurvSite::load: terrain, hut, chests) cell by cell with
the Java trace's `world_initial` stream (the world in the trace bounds at tick 0). Prints per build the number of
differing cells and the most common (java, sim) pairs. (The trace writes cave_air as air in some builds.)"""
import gzip,json,struct,glob,sys,collections
G=sys.argv[1]; TR=sys.argv[2]; STATES=sys.argv[3] if len(sys.argv)>3 else '/data/reference/mc/states.tsv'
# sim state id -> java name
names={}
for i,l in enumerate(open(STATES)):
    if i==0: continue
    f=l.rstrip('\n').split('\t'); sid=int(f[0])
    props=f[2]
    names['minecraft:'+f[1]+('['+props+']' if props else '')]=sid
tot=collections.Counter(); ex=0
for f in sorted(glob.glob(TR+'/*.mcbt')):
    d=gzip.decompress(open(f,'rb').read()); n=struct.unpack('<I',d[8:12])[0]; j=json.loads(d[16:16+n])
    b=j['build']
    try: sim=open(f'{G}/{b}.grid','rb').read()
    except: continue
    st=j["streams"]["world_initial"]; base=(16+n+7)//8*8
    # find stream data offset: streams are laid out in order after the header; compute offset of this stream
    off=base
    for k,v in j['streams'].items():
        if k=='world_initial': break
        for c in v.get('chunks',[]):
            pass
    data=d[base:]
    tab=j['tables']['states']
    cells=[]
    bad=False
    for ch in st['chunks']:
        (o1,l1),(o2,l2)=ch['cols']
        sts=struct.unpack(f'<{l1//4}I',data[o1:o1+l1]); runs=struct.unpack(f'<{l2//4}I',data[o2:o2+l2])
        for s,r in zip(sts,runs):
            if s>=len(tab): bad=True; break
            cells += [names.get(tab[s],-1)]*r
    if bad: print(b,'decode?', len(st['chunks']), len(tab)); continue
    simc=struct.unpack(f'<{len(sim)//2}H',sim)
    if len(cells)!=len(simc): print(b,'size',len(cells),len(simc)); continue
    diff=[(i,cells[i],simc[i]) for i in range(len(cells)) if cells[i]!=simc[i]]
    sz=j['bounds']['size']
    c=collections.Counter()
    for i,a,s in diff:
        inv={v:k for k,v in names.items()} if not ex else inv
        c[(inv.get(a,'?')[10:50], inv.get(s,'?')[10:50])]+=1
    print(b, len(diff), 'of', len(cells), c.most_common(4))
