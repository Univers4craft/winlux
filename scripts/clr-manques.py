#!/usr/bin/env python3
"""Manques d'un programme .NET face à notre mscorlib (#733).

Usage : python3 scripts/clr-manques.py Programme.exe build/bcl/mscorlib.dll [--detail]

Lit les métadonnées ECMA-335 des deux fichiers (même lecteur que
scripts/clr-inventaire.py), puis liste les types que le programme référence
et que notre mscorlib ne définit pas, groupés par assembly et espace de noms,
et les membres manquants des types qui existent déjà. Comparaison par nom :
les types servis par le moteur lui-même (Thread, Monitor…) apparaissent comme
manquants alors qu'ils ne le sont pas."""
import struct,sys,collections,re

def lire(chemin):
    def u16(b,o):return struct.unpack_from('<H',b,o)[0]
    def u32(b,o):return struct.unpack_from('<I',b,o)[0]
    d=open(chemin,'rb').read()
    pe=u32(d,0x3c);nsec=u16(d,pe+6);opt=pe+24;magic=u16(d,opt)
    dd=opt+(96 if magic==0x10b else 112)
    secs=[];so=opt+u16(d,pe+20)
    for i in range(nsec):
        o=so+40*i;secs.append((u32(d,o+12),u32(d,o+8),u32(d,o+20)))
    def rva(r):
        for va,vs,raw in secs:
            if va<=r<va+max(vs,1):return raw+r-va
        raise Exception(hex(r))
    cli=rva(u32(d,dd+14*8));md=rva(u32(d,cli+8));flags=u32(d,cli+16)
    vl=u32(d,md+12);o=md+16+vl+2;ns=u16(d,o);o+=2;st={}
    for i in range(ns):
        off,sz=u32(d,o),u32(d,o+4);o+=8;e=d.index(b'\0',o);name=d[o:e].decode();o=(e+4)&~3;st[name]=(md+off,sz)
    T=st['#~'][0];hs=d[T+6];valid=struct.unpack_from('<Q',d,T+8)[0];o=T+24;rows={}
    for t in range(64):
        if valid>>t&1:rows[t]=u32(d,o);o+=4
    SI=4 if hs&1 else 2;GI=4 if hs&2 else 2;BI=4 if hs&4 else 2
    def R(t):return rows.get(t,0)
    def idx(t):return 4 if R(t)>0xffff else 2
    def cidx(ts,bits):return 4 if max(R(t) for t in ts if t is not None)>= (1<<(16-bits)) else 2
    TDOR=[2,1,0x1b];HC=[4,8,0x17];HCA=[6,4,1,2,8,9,10,0,0xe,0x17,0x14,0x11,0x1a,0x1b,0x20,0x23,0x26,0x27,0x28,0x2a,0x2c,0x2b];
    HFM=[4,0xa];HDS=[2,6,0x20];MRP=[2,1,0x1a,6,0x1b];HS=[0x14,0x17];MD=[6,0xa];MF=[4,6];IMPL=[0x26,0x23,0x27];CAT=[None,None,6,0xa,None];RS=[0,0x1a,0x23,1];TOMD=[2,6]
    S='s';G='g';B='b'
    def ci(ts,bits):return ('c',ts,bits)
    sch={0:[2,S,G,G,G],1:[ci(RS,2),S,S],2:[4,S,S,ci(TDOR,2),('i',4),('i',6)],3:[('i',4)],4:[2,S,B],5:[('i',6)],6:[4,2,2,S,B,('i',8)],7:[('i',8)],8:[2,2,S],9:[('i',2),ci(TDOR,2)],
    0xa:[ci(MRP,3),S,B],0xb:[1,1,ci(HC,2),B],0xc:[ci(HCA,5),ci(CAT,3),B],0xd:[ci(HFM,1),B],0xe:[2,ci(HDS,2),B],0xf:[2,4,('i',2)],0x10:[4,('i',4)],0x11:[B],0x12:[('i',2),('i',0x14)],0x13:[('i',0x14)],0x14:[2,S,ci(TDOR,2)],
    0x15:[('i',2),('i',0x17)],0x16:[('i',0x17)],0x17:[2,S,B],0x18:[2,('i',6),ci(HS,1)],0x19:[('i',2),ci(MD,1),ci(MD,1)],0x1a:[S],0x1b:[B],0x1c:[2,ci(MF,1),S,('i',0x1a)],0x1d:[4,('i',4)],0x1e:[4,4],0x1f:[4],
    0x20:[4,2,2,2,2,4,B,S,S],0x21:[4],0x22:[4,4,4],0x23:[2,2,2,2,4,B,S,S,B],0x24:[4,('i',0x23)],0x25:[4,4,4,('i',0x23)],0x26:[4,S,B],0x27:[4,4,S,S,ci(IMPL,2)],0x28:[4,4,S,ci(IMPL,2)],0x29:[('i',2),('i',2)],0x2a:[2,2,ci(TOMD,1),S],0x2b:[ci(MD,1),B],0x2c:[('i',0x2a),ci(TDOR,2)]}
    def sz(c):
        if c==S:return SI
        if c==G:return GI
        if c==B:return BI
        if isinstance(c,int):return c
        if c[0]=='i':return idx(c[1])
        return cidx(c[1],c[2])
    tab={}
    for t in sorted(rows):
        cols=sch[t];w=[sz(c) for c in cols];rs=[]
        for r in range(rows[t]):
            vals=[]
            for c in w:
                vals.append(u32(d,o) if c==4 else (u16(d,o) if c==2 else d[o]));o+=c
            rs.append(vals)
        tab[t]=rs
    def sstr(i):
        a=st['#Strings'][0]+i;return d[a:d.index(b'\0',a)].decode('utf-8','replace')
    def blob(i):
        a=st['#Blob'][0]+i;b=d[a]
        if b&0x80==0:n=b;a+=1
        elif b&0xc0==0x80:n=((b&0x3f)<<8)|d[a+1];a+=2
        else:n=((b&0x1f)<<24)|(d[a+1]<<16)|(d[a+2]<<8)|d[a+3];a+=4
        return d[a:a+n]
    def tdor(v):
        t=[2,1,0x1b][v&3];r=v>>2;return t,r
    def tname(t,r):
        if t==1:
            row=tab[1][r-1];rs=row[0];kind=[0,0x1a,0x23,1][rs&3];rr=rs>>2
            pre='';
            if kind==1: pre=tname(1,rr)+'/'
            ns=sstr(row[2]);n=sstr(row[1]);
            asm=sstr(tab[0x23][rr-1][6]) if kind==0x23 else '?'
            return pre+(ns+'.' if ns else '')+n+('' if pre else ' ['+asm+']')
        if t==2:
            row=tab[2][r-1];ns=sstr(row[2]);return (ns+'.' if ns else '')+sstr(row[1])
        return 'TypeSpec#%d'%r

    res={'defs':{},'refs':collections.defaultdict(set),'asm':{}}
    tds=tab.get(2,[]);mds=tab.get(6,[]);nested={r[0]:r[1] for r in tab.get(0x29,[])}
    def tdname(i):
        row=tds[i-1];n=sstr(row[1]);ns=sstr(row[2])
        if i in nested: return tdname(nested[i])+'/'+n
        return (ns+'.' if ns else '')+n
    for i,row in enumerate(tds,1):
        fin=tds[i][5] if i<len(tds) else len(mds)+1
        res['defs'][tdname(i)]=set(sstr(mds[k-1][3]) for k in range(row[5],fin))
    def nom(n):
        m=re.search(r' \[(.*)\]',n);base=re.sub(r' \[.*\]','',n)
        if m: res['asm'][base]=m.group(1)
        return base
    for i in range(1,len(tab.get(1,[]))+1): res['refs'][nom(tname(1,i))]
    for r in tab.get(0xa,[]):
        c=r[0];t=[2,1,0x1a,6,0x1b][c&7];rr=c>>3
        if t==1: res['refs'][nom(tname(1,rr))].add(sstr(r[1]))
        elif t==0x1b:
            b=blob(tab[0x1b][rr-1][0])
            if b[0]!=0x15: continue
            v=b[2]
            if v&0x80==0: tok=v
            elif v&0xc0==0x80: tok=((v&0x3f)<<8)|b[3]
            else: tok=((v&0x1f)<<24)|(b[3]<<16)|(b[4]<<8)|b[5]
            if tok&3==1: res['refs'][nom(tname(1,tok>>2))].add(sstr(r[1]))
    return res

prog=lire(sys.argv[1]);bcl=lire(sys.argv[2]);detail='--detail' in sys.argv
manquants=[t for t in sorted(prog['refs']) if t not in bcl['defs']]
partiels=[(t,sorted(m for m in prog['refs'][t] if m not in bcl['defs'][t])) for t in sorted(prog['refs']) if t in bcl['defs']]
partiels=[(t,m) for t,m in partiels if m]
print('%d types used, %d missing, %d existing types with %d missing members'%(len(prog['refs']),len(manquants),len(partiels),sum(len(m) for t,m in partiels)))
groupes=collections.Counter()
for t in manquants:
    ns=t.split('/')[0].rsplit('.',1)[0] if '.' in t.split('/')[0] else ''
    groupes[(prog['asm'].get(t,'?'),ns)]+=1
for (a,ns),n in groupes.most_common(): print('  %4d  %s  [%s]'%(n,ns,a))
print('== missing types (member references)')
for t in sorted(manquants,key=lambda t:-len(prog['refs'][t])):
    print('  %s (%d)%s'%(t,len(prog['refs'][t]),(': '+' '.join(sorted(prog['refs'][t]))) if detail else ''))
print('== missing members of existing types')
for t,m in partiels: print('  %s: %s'%(t,' '.join(m)))
