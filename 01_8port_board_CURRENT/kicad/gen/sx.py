import re,os,functools
SD='/Applications/KiCad/KiCad.app/Contents/SharedSupport/symbols'
def parse(s):
    toks=re.findall(r'"(?:\\.|[^"\\])*"|\(|\)|[^\s()]+',s); st=[[]]
    for t in toks:
        if t=='(': st.append([])
        elif t==')': x=st.pop(); st[-1].append(x)
        else: st[-1].append(t)
    return st[0][0]
def dump(x,ind=0):
    if isinstance(x,str): return x
    if all(isinstance(a,str) for a in x): return '('+' '.join(x)+')'
    o='('; first=True
    for a in x:
        if isinstance(a,str): o+=('' if first else ' ')+a
        else: o+='\n'+'\t'*(ind+1)+dump(a,ind+1)
        first=False
    return o+'\n'+'\t'*ind+')'
@functools.lru_cache(None)
def lib(name,path=None):
    d=parse(open(path or f'{SD}/{name}.kicad_sym').read())
    return {s[1].strip('"'):s for s in d if isinstance(s,list) and s[0]=='symbol'}
def get(libname,name,path=None):
    import copy
    L=lib(libname,path); s=copy.deepcopy(L[name])
    ext=[a for a in s if isinstance(a,list) and a[0]=='extends']
    if ext:
        base=get(libname,ext[0][1].strip('"'),path); bn=base[1].strip('"').split(':')[-1]
        props={a[1]:a for a in s if isinstance(a,list) and a[0]=='property'}
        out=[]
        seen=set()
        for a in base:
            if isinstance(a,list) and a[0]=='property':
                seen.add(a[1]); out.append(props.get(a[1],a))
            elif isinstance(a,list) and a[0]=='symbol':
                a[1]=a[1].replace(bn,name,1); out.append(a)
            else: out.append(a)
        s=out; s[1]='"%s"'%name
    return s
def pins(s):
    r=[]
    for u in s:
        if isinstance(u,list) and u[0]=='symbol':
            unit=int(u[1].strip('"').split('_')[-2])
            for p in u:
                if isinstance(p,list) and p[0]=='pin':
                    d={a[0]:a for a in p if isinstance(a,list)}
                    r.append(dict(unit=unit,type=p[1],x=float(d['at'][1]),y=float(d['at'][2]),rot=float(d['at'][3]),name=d['name'][1].strip('"'),num=d['number'][1].strip('"'),hide=('hide' in p) or ('hide' in d)))
    return r
def props(s): return {a[1].strip('"'):a[2].strip('"') for a in s if isinstance(a,list) and a[0]=='property'}
