"""Regenerate the two metric flange OBJs with numpy and mapbox-earcut 2.0.0."""
from collections import Counter, defaultdict
from math import cos, sin, tau
from pathlib import Path

import mapbox_earcut
import numpy as np


def circle(radius, center=(0, 0), segments=48):
    x, y = center
    return [(x + radius * cos(tau*i/segments), y + radius * sin(tau*i/segments))
            for i in range(segments)]


def perimeter(inset):
    ring = []
    for corner, (cx, cy) in enumerate([(38,32), (-38,32), (-38,-32), (38,-32)]):
        for j in range(9):
            angle = tau * (corner + j/8)/4
            ring.append((cx + (6-inset)*cos(angle), cy + (6-inset)*sin(angle)))
    return ring


def mesh(bore, path):
    vertices = {}
    groups = defaultdict(list)

    def index(point):
        key = tuple(round(v, 5) for v in point)
        return vertices.setdefault(key, len(vertices)+1)

    def loft(group, bottom, z0, top, z1, inside=False):
        assert len(bottom) == len(top)
        for i in range(len(bottom)):
            j = (i+1) % len(bottom)
            a, b, c, d = [index((*point, z)) for point, z in
                           ((bottom[i],z0),(bottom[j],z0),(top[j],z1),(top[i],z1))]
            triangles = [(a,b,c), (a,c,d)]
            groups[group].extend(tuple(reversed(t)) if inside else t for t in triangles)

    def plate_face(z, center_radius, mount_radius, facing_up):
        rings = [perimeter(0.8), circle(center_radius)]
        rings.extend(circle(mount_radius, xy, 24) for xy in centers)
        points = np.array([p for ring in rings for p in ring], dtype='float64')
        ends = np.cumsum([len(ring) for ring in rings], dtype='uint32')
        for triangle in mapbox_earcut.triangulate_float64(points, ends).reshape(-1,3):
            a,b,c = (points[i] for i in triangle)
            cross = (b[0]-a[0])*(c[1]-a[1]) - (b[1]-a[1])*(c[0]-a[0])
            if (cross > 0) != facing_up:
                b,c = c,b
            groups['Plate'].append(tuple(index((*p,z)) for p in (a,b,c)))

    centers = [(x,y) for x in (-32.3,32.3) for y in (-26.8,26.8)]
    plate_face(0, 26.53, 4.15, False)
    plate_face(10, 29, 6.6, True)
    for i0,z0,i1,z1 in [(0.8,0,0,0.8), (0,0.8,0,9.2), (0,9.2,0.8,10)]:
        loft('Plate', perimeter(i0), z0, perimeter(i1), z1)
    for k,xy in enumerate(centers, 1):
        inner, outer = circle(4.15,xy,24), circle(6.6,xy,24)
        for r0,z0,r1,z1 in [(inner,0,inner,6.4),(inner,6.4,outer,6.4),(outer,6.4,outer,10)]:
            loft(f'Mount_{k}',r0,z0,r1,z1,inside=True)
    for r0,z0,r1,z1 in [(29,10,29,10.4),(29,10.4,26.53,14.2),(26.53,14.2,26.53,24.27),(26.53,24.27,25.8,25)]:
        loft('Hub',circle(r0),z0,circle(r1),z1)
    radius = bore/2
    for r0,z0,r1,z1 in [(26.53,0,radius,0),(radius,0,radius,23.8),
                          (radius,23.8,radius+1.2,25),(radius+1.2,25,25.8,25)]:
        loft('Bore',circle(r0),z0,circle(r1),z1,inside=True)

    edges = Counter((a,b) for faces in groups.values() for face in faces
                    for a,b in zip(face, face[1:]+face[:1]))
    assert all(count == 1 and edges[b,a] == 1 for (a,b),count in edges.items())
    with path.open('w',encoding='ascii',newline='\n') as out:
        out.write('# Mounting flange, millimetres, Z up\n')
        for x,y,z in vertices:
            out.write(f'v {x:.5f} {y:.5f} {z:.5f}\n')
        for group, faces in groups.items():
            out.write(f'g {group}\n')
            for a,b,c in faces:
                out.write(f'f {a} {b} {c}\n')


if __name__ == '__main__':
    root = Path(__file__).resolve().parent
    for branch,bore in [('main',26),('wide-bore',38)]:
        dest = root / branch
        dest.mkdir(exist_ok=True)
        mesh(bore, dest / 'flange.obj')
