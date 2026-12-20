"""Render the two specimen PNGs with NumPy and Pillow. Dimensions are in mm."""
from pathlib import Path
import numpy as np
from PIL import Image, ImageFilter

HERE = Path(__file__).parent
W,H = 736,512

def unit(v):
    return v / np.linalg.norm(v,axis=-1,keepdims=True)

def shape(p, radius):
    x,y,z=p.T
    # Rounded square base with a bevel and a circular raised hub.
    a=np.abs(x)-38; b=np.abs(y)-32
    rounded_rect=np.hypot(np.maximum(a,0), np.maximum(b,0))+np.minimum(np.maximum(a,b),0)-6
    edge=np.stack((rounded_rect + 0.8,np.abs(z-5)-4.2),axis=1)
    slab=np.linalg.norm(np.maximum(edge,0),axis=1)+np.minimum(edge.max(axis=1),0)-0.8
    rho=np.hypot(x,y)
    # Lower collar, taper and lip. Signed axial/radial planes are conservative.
    hub_radius=np.where(z<14.2,29.0-np.clip(z-10.4,0,3.8)*0.65,26.53)
    hub=np.maximum.reduce((rho-hub_radius,9-z,z-25.0,(rho+z-50.8)*0.707))
    solid=np.minimum(slab,hub)
    # Chamfer the central bore. Four counterbored mounting holes go through.
    bore=radius+np.clip(z-23.8,0,1.2)
    solid=np.maximum(solid,bore-rho)
    hole_r=np.hypot(np.abs(x)-32.3,np.abs(y)-26.8)
    holes=np.minimum(hole_r-4.15,np.maximum(hole_r-6.6,6.4-z))
    return np.maximum(solid,-holes)

def render(bore_diameter, filename):
    radius=bore_diameter/2
    toward=unit(np.array([.88,-1.25,.89]))
    right=unit(np.cross(np.array([0.,0.,1.]),toward))
    up=np.cross(toward,right)
    u,v=np.meshgrid((np.arange(W)+.5-W/2)/W*127,(H/2-np.arange(H)-.5)/W*127)
    pos=(np.array([0,0,8.5])+u[...,None]*right+v[...,None]*up+100*toward).reshape(-1,3)
    origin=pos.copy()
    ids=np.arange(len(pos))
    hits=[]
    for _ in range(125):
        if not len(ids): break
        vals=shape(pos[ids],radius)
        hit=vals<.018
        hits.append(ids[hit])
        keep=(~hit)&(pos[ids,2]>-.4)
        ids=ids[keep]
        pos[ids]-=np.maximum(vals[keep]*.86,.012)[:,None]*toward
    ix=np.concatenate(hits)
    p=pos[ix]
    eps=.026
    n=unit(np.stack([shape(p+e,radius)-shape(p-e,radius) for e in np.eye(3)*eps],axis=1))
    key=unit(np.array([-.55,-.53,1.]))
    diffuse=np.clip(n@key,0,1)
    from_right=np.clip(n@unit(np.array([1,.5,.4])),0,1)
    specular=np.maximum(n@unit(key+toward),0)**17
    ao=np.ones(len(p))
    for dist,weight in [(1.2,.21),(3,.17),(7,.19)]:
        free=shape(p+n*dist,radius)
        ao-=weight*np.clip(1-free/dist,0,1)
    x,y,z=p.T
    rho=np.hypot(x,y)
    # Subtle circular tooling marks only on upward-facing hub surfaces.
    machining=np.cos(rho*10.)*np.clip((n[:,2]-.8)*5,0,1)*(z>15)*.011
    light=(.47+.45*diffuse+.18*from_right+specular*.44+machining)*ao
    reflected=(1-np.maximum(n@toward,0))**3
    metal=np.array([.69,.76,.76])*light[:,None]+reflected[:,None]*[.08,.10,.10]
    # A pale anodised top land catches light at the edge of the bore.
    surface=(np.abs(rho-radius-1.25)<.25)&(z>24.65)
    metal[surface]+=np.array([.08,.09,.085])
    pixels=np.zeros((H*W,4),dtype=np.uint8)
    pixels[ix,:3]=np.clip(metal*255,0,255).astype(np.uint8)
    pixels[ix,3]=255
    part=Image.fromarray(pixels.reshape(H,W,4))
    # A soft contact shadow is separate from the material and preserves the alpha background.
    floor=origin-(origin[:,2:3]/toward[2])*toward
    fx,fy=floor[:,:2].T
    d=np.hypot(np.maximum(np.abs(fx-1.5)-37,0),np.maximum(np.abs(fy-2)-31,0))-4
    alpha=np.clip(.52*np.exp(-np.maximum(d,0)**2/45),0,1)
    under=Image.new("RGBA",(W,H),(2,12,14,0))
    under.putalpha(Image.fromarray(np.asarray(alpha.reshape(H,W)*255,dtype=np.uint8)).filter(ImageFilter.GaussianBlur(3.2)))
    under.alpha_composite(part)
    under.crop((0, 43, W, H - 24)).save(HERE / filename, optimize=True)
    print(filename,len(ix))

if __name__=="__main__":
    render(26,"flange-main.png")
    render(38,"flange-wide-bore.png")
