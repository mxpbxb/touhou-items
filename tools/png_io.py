import zlib,struct,sys,os
def rd(p):
    b=open(p,'rb').read(); i=8; d=b''; pal=trns=None
    while i<len(b):
        n,=struct.unpack('>I',b[i:i+4]); t=b[i+4:i+8]; c=b[i+8:i+8+n]; i+=12+n
        if t==b'IHDR': w,h,bd,ct=struct.unpack('>IIBB',c[:10])
        elif t==b'PLTE': pal=c
        elif t==b'tRNS': trns=c
        elif t==b'IDAT': d+=c
    d=zlib.decompress(d); ch={0:1,2:3,3:1,4:2,6:4}[ct]; st=(w*ch*bd+7)//8; bp=max(1,ch*bd//8); prev=bytearray(st); px=[]; o=0
    for y in range(h):
        f=d[o]; r=bytearray(d[o+1:o+1+st]); o+=1+st
        for x in range(st):
            a=r[x-bp] if x>=bp else 0; u=prev[x]; c=prev[x-bp] if x>=bp else 0
            if f==4:
                q=a+u-c; pa,pb,pc=abs(q-a),abs(q-u),abs(q-c); e=a if pa<=pb and pa<=pc else u if pb<=pc else c
            else: e=[0,a,u,(a+u)//2][f]
            r[x]=(r[x]+e)&255
        prev=r; row=[]
        for x in range(w):
            if bd<8: v=(r[x*bd//8]>>(8-bd-(x*bd)%8))&((1<<bd)-1); s=[v]
            else: s=r[x*ch:x*ch+ch]
            if ct==3: v=s[0]; row.append((*pal[3*v:3*v+3], trns[v] if trns and v<len(trns) else 255))
            elif ct==0: g=s[0]*255//((1<<bd)-1); row.append((g,g,g,255))
            elif ct==2: row.append((*s,255))
            elif ct==4: row.append((s[0],)*3+(s[1],))
            else: row.append(tuple(s))
        px.append(row)
    return w,h,px
def wr(p,w,h,px):
    raw=b''.join(b'\0'+b''.join(bytes(q) for q in r) for r in px); k=lambda t,c: struct.pack('>I',len(c))+t+c+struct.pack('>I',zlib.crc32(t+c))
    open(p,'wb').write(b'\x89PNG\r\n\x1a\n'+k(b'IHDR',struct.pack('>IIBBBBB',w,h,8,6,0,0,0))+k(b'IDAT',zlib.compress(raw,9))+k(b'IEND',b''))
def sheet(out,fs,cell=256,cols=4,bg=(70,70,70,255)):
    R=(len(fs)+cols-1)//cols; W=cols*(cell+8); H=R*(cell+8); im=[[bg]*W for _ in range(H)]
    for i,f in enumerate(fs):
        w,h,px=rd(f); h=min(h,w); s=cell//w; ox=(i%cols)*(cell+8); oy=(i//cols)*(cell+8)
        for y in range(h*s):
            for x in range(w*s):
                q=px[y//s][x//s]
                if q[3]>8: im[oy+y][ox+x]=(*q[:3],255)
    wr(out,W,H,im)
