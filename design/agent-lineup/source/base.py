import math
import sys
from pathlib import Path
from itertools import product

import numpy as np
from PIL import Image

N = 720
S = 149
TAU = 2 * math.pi
HERE = Path(__file__).parent
FRAMES = 96
ZERO = np.eye(3)


def unit(v):
    return np.asarray(v) / np.linalg.norm(v)


def rgb(code):
    return np.array(tuple(bytes.fromhex(code)), dtype=float)


CAM = unit((.46, -.87, .36))
RIGHT = unit((-CAM[1], CAM[0], 0))
UP = np.cross(CAM, RIGHT)
KEY = unit((-.55, -.62, .94))
FILL = unit((.8, .55, .6))
HALF = unit(KEY + CAM)

TEAL = rgb('189c97')
AQUA = rgb('3cc4b6')
SEA = rgb('136f73')
PETROL = rgb('214653')
DARK = rgb('263449')
CREAM = rgb('fff3cd')
BONE = rgb('fcdb9b')
ORANGE = rgb('f19145')
YELLOW = rgb('ffd361')
METAL = rgb('afbbc9')
GRAY = rgb('668094')
WHITE = rgb('fffdf4')
STAGE = rgb('dbd7ed')


def rx(a):
    c, s = math.cos(a), math.sin(a)
    return np.array([[1, 0, 0], [0, c, -s], [0, s, c]])


def ry(a):
    c, s = math.cos(a), math.sin(a)
    return np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])


def rz(a):
    c, s = math.cos(a), math.sin(a)
    return np.array([[c, -s, 0], [s, c, 0], [0, 0, 1]])


def transform(points, center, rot):
    return np.asarray(points) @ rot.T + center


def project(points):
    points = np.asarray(points)
    return np.stack((N * .515 + S * (points @ RIGHT),
                     N * .767 - S * (points @ UP),
                     points @ CAM), axis=-1)


class Render:
    def __init__(self, pixels):
        self.pixels = pixels.copy()
        self.depth = np.full((N, N), -np.inf, dtype=np.float32)

    def face(self, points, normal, base, sheen=.1):
        view = normal @ CAM
        if view <= .00001:
            return
        diffuse = max(0, normal @ KEY)
        fill = max(0, normal @ FILL)
        spec = max(0, normal @ HALF) ** 14 * sheen
        color = np.uint8(np.clip(base * (.64 + .39 * diffuse + .16 * fill)
                                 + spec * np.array([255, 246, 235]), 0, 255))
        p = project(points)
        for i in range(1, len(p) - 1):
            self.triangle(p[0], p[i], p[i + 1], color)

    def triangle(self, a, b, c, color):
        x0 = max(0, int(np.floor(min(a[0], b[0], c[0]))))
        x1 = min(N, int(np.ceil(max(a[0], b[0], c[0]))))
        y0 = max(0, int(np.floor(min(a[1], b[1], c[1]))))
        y1 = min(N, int(np.ceil(max(a[1], b[1], c[1]))))
        if x0 >= x1 or y0 >= y1:
            return
        u, v = b - a, c - a
        denominator = u[0] * v[1] - v[0] * u[1]
        if abs(denominator) < 1e-7:
            return
        x = np.arange(x0, x1, dtype=np.float32)[None, :] + .5 - a[0]
        y = np.arange(y0, y1, dtype=np.float32)[:, None] + .5 - a[1]
        wu = (v[1] * x - v[0] * y) / denominator
        wv = (u[0] * y - u[1] * x) / denominator
        z = a[2] + wu * u[2] + wv * v[2]
        depth = self.depth[y0:y1, x0:x1]
        mask = (wu >= -.00001) & (wv >= -.00001) & (wu + wv <= 1.00001) & (z > depth)
        depth[mask] = z[mask]
        self.pixels[y0:y1, x0:x1][mask] = color

    def box(self, center, size, base, bevel=.035, rot=ZERO, sheen=.1):
        half = np.array(size) / 2
        bevel = min(bevel, min(half) * .8)
        core = half - bevel
        axes = np.eye(3)
        for axis, normal in enumerate(axes):
            u, v = [j for j in range(3) if j != axis]
            for sign in (-1, 1):
                p = []
                for su, sv in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                    vertex = np.zeros(3)
                    vertex[axis] = sign * half[axis]
                    vertex[u], vertex[v] = su * core[u], sv * core[v]
                    p.append(vertex)
                self.face(transform(p, center, rot), rot @ normal * sign, base, sheen)
        if bevel <= 0:
            return
        for along in range(3):
            u, v = [j for j in range(3) if j != along]
            for su, sv in product((-1, 1), repeat=2):
                n = unit(axes[u] * su + axes[v] * sv)
                points = []
                for end, axis in ((-1, u), (1, u), (1, v), (-1, v)):
                    p = axes[along] * end * core[along] + axes[u] * su * core[u] + axes[v] * sv * core[v]
                    p[axis] += bevel * (su if axis == u else sv)
                    points.append(p)
                self.face(transform(points, center, rot), rot @ n, base, sheen + .10)
        for signs in product((-1, 1), repeat=3):
            p = [core * signs + bevel * a * signs for a in axes]
            self.face(transform(p, center, rot), rot @ unit(signs), base, sheen + .10)

    def tube(self, center, radius, height, base, rot=ZERO, sides=24, bevel=.012, sheen=.11, aspect=1):
        a = np.arange(sides) * TAU / sides
        radial = np.stack((np.cos(a), np.sin(a), np.zeros(sides)), axis=1)
        shape = [(-height / 2, radius - bevel), (-height / 2 + bevel, radius),
                 (height / 2 - bevel, radius), (height / 2, radius - bevel)]
        rings = [transform(radial * (r, r * aspect, 1) + (0, 0, z), center, rot) for z, r in shape]
        self.face(rings[0], -rot[:, 2], base, sheen)
        self.face(rings[-1], rot[:, 2], base, sheen)
        for j in range(sides):
            k = (j + 1) % sides
            n = unit(radial[j] + radial[k])
            for tier, z in enumerate((-1, 0, 1)):
                normal = rot @ unit(n + (0, 0, z))
                p = (rings[tier][j], rings[tier][k], rings[tier + 1][k], rings[tier + 1][j])
                self.face(p, normal, base, sheen + abs(z) * .06)

    def wrench(self, center, rot):
        outline = [(-.083, -.29), (.083, -.29), (.099, .16), (.232, .28),
                   (.258, .43), (.193, .565), (.131, .562), (.115, .411),
                   (.053, .365), (-.053, .365), (-.115, .411), (-.131, .562),
                   (-.193, .565), (-.258, .43), (-.232, .28), (-.099, .16)]
        pts = np.asarray(outline)
        indices = list(range(len(pts)))

        def cross(a, b):
            return a[0] * b[1] - a[1] * b[0]

        while len(indices) >= 3:
            for i, b in enumerate(indices):
                a, c = indices[i - 1], indices[(i + 1) % len(indices)]
                ua, ub, uc = pts[[a, b, c]]
                if cross(ub - ua, uc - ub) <= 1e-8:
                    continue
                if any(all(x >= -1e-8 for x in (
                    cross(ub - ua, pts[p] - ua), cross(uc - ub, pts[p] - ub),
                    cross(ua - uc, pts[p] - uc)
                )) for p in indices if p not in (a, b, c)):
                    continue
                for dy in (-1, 1):
                    face = [(x, dy * .061, z) for x, z in pts[[a, b, c]]]
                    self.face(transform(face, center, rot), rot[:, 1] * dy, METAL, .24)
                indices.pop(i)
                break
            else:
                raise ValueError('wrench contour cannot be triangulated')
        for i, (a, b) in enumerate(zip(pts, np.roll(pts, -1, axis=0))):
            along = b - a
            normal = unit((along[1], 0, -along[0]))
            edge = [(a[0], -.061, a[1]), (b[0], -.061, b[1]),
                    (b[0], .061, b[1]), (a[0], .061, a[1])]
            self.face(transform(edge, center, rot), rot @ normal, GRAY, .17)
            for dy in (-1, 1):
                p, q = a - normal[[0, 2]] * .018, b - normal[[0, 2]] * .018
                edge = [(a[0], dy * .060, a[1]), (b[0], dy * .060, b[1]),
                        (q[0], dy * .067, q[1]), (p[0], dy * .067, p[1])]
                self.face(transform(edge, center, rot), rot @ unit(normal + (0, dy, 0)), METAL, .32)

    def shade(self, x, y, width, height, color, opacity):
        px, py, _ = project((x, y, .004))
        alpha = np.exp(-((GRID_X - px) / width) ** 2 - ((GRID_Y - py) / height) ** 2) * opacity
        self.pixels[:, :] = np.uint8(np.clip(self.pixels * (1 - alpha[:, :, None])
                                               + color * alpha[:, :, None], 0, 255))


