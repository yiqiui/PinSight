# -*- coding: utf-8 -*-
"""v10 icon generator: calm neutral 'capture lens' mark (Concept B).

Charcoal viewfinder brackets + terracotta lens on warm cream — the flat,
restrained language of Claude/GPT developer tools. Reads as both 'locate'
(viewfinder) and 'capture' (lens), with a soft pin stem so it is also PinSight.
"""
import os, struct
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.normpath(os.path.join(HERE, '..', 'assets'))
S = 1024
CREAM_T = (255, 251, 245, 255)
CREAM_B = (246, 239, 229, 255)
RIM = (222, 210, 195, 255)
INK = (41, 48, 60, 255)
CLAY = (194, 95, 58, 255)
INK_L = (61, 69, 84, 255)

def squircle(r=0.225):
    m = Image.new('L', (S, S), 0)
    ImageDraw.Draw(m).rounded_rectangle([0,0,S-1,S-1], radius=int(S*r), fill=255)
    return m

def plate():
    g = Image.composite(Image.new('RGBA',(S,S),CREAM_B),Image.new('RGBA',(S,S),CREAM_T),
                        Image.linear_gradient('L').resize((S,S)))
    o = Image.new('RGBA',(S,S),(0,0,0,0)); o.paste(g,(0,0),squircle())
    ImageDraw.Draw(o).rounded_rectangle([7,7,S-8,S-8], radius=int(S*0.215), outline=RIM, width=5)
    return o

def capsule(d, p1, p2, w, fill):
    d.line([p1,p2], fill=fill, width=w); r=w/2
    for x,y in (p1,p2): d.ellipse([x-r,y-r,x+r,y+r], fill=fill)

def glyph(d, small=False):
    color = INK_L if small else INK
    m = int(S*(0.245 if small else 0.26)); b = int(S*(0.755 if small else 0.74))
    ln = int(S*(0.215 if small else 0.20)); w = int(S*(0.062 if small else 0.055))
    for x,sx in ((m,1),(b,-1)):
        for y,sy in ((m,1),(b,-1)):
            capsule(d,(x,y),(x+sx*ln,y),w,color)
            capsule(d,(x,y),(x,y+sy*ln),w,color)
    cx=int(S*0.47); cy=int(S*0.50); R=int(S*0.135); rw=int(S*(0.058 if small else 0.052))
    d.ellipse([cx-R,cy-R,cx+R,cy+R], outline=CLAY if not small else color, width=rw)
    d.ellipse([cx-int(S*0.040),cy-int(S*0.040),cx+int(S*0.040),cy+int(S*0.040)], fill=color)
    stem_w = int(S*(0.062 if small else 0.055))
    capsule(d,(cx,cy),(cx+int(S*0.16),cy+int(S*0.20)),stem_w,color)

def master(small=False):
    img=plate(); glyph(ImageDraw.Draw(img), small); return img

def dib_entry(img):
    w,h=img.size; rgba=img.convert('RGBA'); px=bytearray()
    for y in range(h-1,-1,-1):
        for x in range(w):
            r_,g_,b_,a=rgba.getpixel((x,y)); px += bytes((b_,g_,r_,a))
    mask=bytes(((w+31)//32)*4*h)
    hdr=struct.pack('<IiiHHIIiiII',40,w,h*2,1,32,0,len(px)+len(mask),0,0,0,0)
    return hdr+bytes(px)+mask

def write_ico(path, images):
    entries=[]; off=6+16*len(images); data=bytearray()
    for img in images:
        e=dib_entry(img); w,h=img.size
        entries.append(struct.pack('<BBBBHHII', w if w<256 else 0, h if h<256 else 0,0,0,1,32,len(e),off))
        data+=e; off+=len(e)
    with open(path,'wb') as f: f.write(struct.pack('<HHH',0,1,len(images))+b''.join(entries)+bytes(data))

def build():
    m=master(); ms=master(True)
    at=lambda s,small=False:(ms if small else m).resize((s,s),Image.LANCZOS)
    m.resize((512,512),Image.LANCZOS).save(os.path.join(ASSETS,'icon.png'))
    ms.resize((64,64),Image.LANCZOS).save(os.path.join(ASSETS,'icon_glyph.png'))
    write_ico(os.path.join(ASSETS,'icon.ico'),[at(s,True) for s in (16,24,32)]+[at(s) for s in (48,64,128,256)])
    write_ico(os.path.join(ASSETS,'tray.ico'),[at(s,True) for s in (16,20,24,32)])
    print('v10 icons written')

if __name__=='__main__': build()
