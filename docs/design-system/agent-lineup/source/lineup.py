import math
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont
import base as b

# Supersampling factor: draw K times larger, then average K×K blocks to anti-alias every edge.
MODE = sys.argv[1]
K = {'icons': 8, 'animate': 4}.get(MODE, 3)
OUT_W, OUT_H = 1384, 548
W, H = OUT_W * K, OUT_H * K
b.N = max(W, H)
b.S = 118 * K
b.CAM = b.unit((.39, -.91, .29))
b.RIGHT = b.unit((-b.CAM[1], b.CAM[0], 0))
b.UP = np.cross(b.CAM, b.RIGHT)
b.KEY = b.unit((-.52, -.65, 1.03))
b.FILL = b.unit((.72, .44, .83))
b.HALF = b.unit(b.KEY + b.CAM)
VIEW_X = W / 2
BASE_Y = 421 * K
FPS = 20
DURATION = 5.4
TAU = math.tau
WORK = Path(__file__).parent
X_AXIS = np.array((1., 0., 0.))
Y_AXIS = np.array((0., 1., 0.))
Z_AXIS = np.array((0., 0., 1.))
GOLD = b.rgb('ffcb3a')
GOLD_SHADOW = b.rgb('eba428')
INK = b.rgb('3b2b29')
CREAM = b.rgb('fff2ce')
NOSE = b.rgb('d77929')
WHITE = b.rgb('fafafd')
SHADOW = b.rgb('605e7b')
SEAM = b.rgb('667491')
IDENTITY = np.eye(3)
MESH = 2  # finer domes and tubes so flat-shaded facets stop showing at icon size

CAST = [
    dict(name='Codex', x=206, body='414dac', accent='687be4', legs='30395c',
         dark='243265', light='baffc5', base='bcc8ef', side=-1, start=.27),
    dict(name='Claude Code', x=528, body='b94e39', accent='e97652', legs='675140',
         dark='7e332a', light='ffe3a7', base='efd1bf', side=1, start=1.1),
    dict(name='Antigravity', x=856, body='623e9e', accent='8764dc', legs='453465',
         dark='352755', light='b9fcf8', base='d3c4f0', side=1, start=2.04),
    dict(name='pi', x=1180, body='25856a', accent='43ad87', legs='304d58',
         dark='18574d', light='ffe583', base='c0e2d6', side=-1, start=3.17),
]


def project(points):
    points = np.asarray(points)
    return np.stack((VIEW_X + b.S * (points @ b.RIGHT),
                     BASE_Y - b.S * (points @ b.UP),
                     points @ b.CAM), axis=-1)


b.project = project


class Render(b.Render):
    def __init__(self, pixels, depth=None):
        self.pixels = pixels.copy()
        self.depth = np.full((H, W), -np.inf, dtype=np.float32) if depth is None else depth.copy()

    def shade(self, x, y, width, height, color, opacity, z=0):
        width, height = width * K, height * K
        px, py, _ = project((x, y, z))
        xlo, xhi = max(0, int(px - 3 * width)), min(W, int(px + 3 * width))
        ylo, yhi = max(0, int(py - 3 * height)), min(H, int(py + 3 * height))
        gx = np.arange(xlo, xhi)[None, :]
        gy = np.arange(ylo, yhi)[:, None]
        alpha = (np.exp(-((gx - px) / width) ** 2 - ((gy - py) / height) ** 2) * opacity)[:, :, None]
        section = self.pixels[ylo:yhi, xlo:xhi]
        section[:] = np.uint8(section * (1 - alpha) + color * alpha)

    def tapered(self, center, size, base, rot, shrink=.25, bevel=.052):
        def taper(points):
            points = np.array(points, dtype=float)
            points[:, 0] *= 1 - shrink * (points[:, 2] / size[2] + .5)
            return b.transform(points, center, rot)

        inner = np.asarray(size) / 2 - bevel
        full = np.asarray(size) / 2
        for fixed in range(3):
            others = [i for i in range(3) if i != fixed]
            for sign in (-1, 1):
                points = []
                for first, second in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                    p = np.zeros(3)
                    p[fixed] = sign * full[fixed]
                    p[others] = inner[others] * [first, second]
                    points.append(p)
                pp = taper(points)
                self.polygon(pp, rot[:, fixed] * sign, base, .16)
        for variable in range(3):
            u, v = [i for i in range(3) if i != variable]
            for su in (-1, 1):
                for sv in (-1, 1):
                    points = []
                    for end, axis in ((-1, u), (1, u), (1, v), (-1, v)):
                        q = np.zeros(3)
                        q[variable], q[u], q[v] = end * inner[variable], su * inner[u], sv * inner[v]
                        q[axis] += bevel * (su if axis == u else sv)
                        points.append(q)
                    self.polygon(taper(points), rot @ b.unit(np.eye(3)[u] * su + np.eye(3)[v] * sv), base, .25)
        for sx in (-1, 1):
            for sy in (-1, 1):
                for sz in (-1, 1):
                    signs = np.array((sx, sy, sz))
                    points = [inner * signs + bevel * axis * signs for axis in np.eye(3)]
                    self.polygon(taper(points), rot @ b.unit(signs), base, .26)

    def polygon(self, points, expected, color, sheen=.1):
        normal = b.unit(np.cross(points[1] - points[0], points[2] - points[0]))
        if normal @ expected < 0:
            normal = -normal
        self.face(points, normal, color, sheen)

    def dome(self, center, radii, rot, color, low=0., high=math.pi / 2, sides=32, tiers=6, shine=.24):
        sides, tiers = sides * MESH, tiers * MESH
        phi = np.arange(sides) * TAU / sides
        angles = np.linspace(low, high - .002, tiers + 1)
        rx, ry, rz = radii
        rings = [
            b.transform(np.column_stack((rx * np.cos(phi) * math.cos(a),
                                         ry * np.sin(phi) * math.cos(a),
                                         np.full(sides, rz * math.sin(a)))), center, rot)
            for a in angles
        ]
        for tier, a in enumerate((angles[:-1] + angles[1:]) / 2):
            for j, p in enumerate(phi + math.pi / sides):
                direction = np.array((math.cos(a) * math.cos(p) / rx, math.cos(a) * math.sin(p) / ry, math.sin(a) / rz))
                k = (j + 1) % sides
                self.face((rings[tier][j], rings[tier][k], rings[tier + 1][k],
                           rings[tier + 1][j]), rot @ b.unit(direction), color, shine)
        self.face(rings[-1], rot[:, 2], color, shine)
        self.face(rings[0], -rot[:, 2], color, shine)

    def claw(self, center, rot, hue=GOLD):
        radius = .149
        inner = .084
        angle = np.linspace(-math.pi / 2 + .54, math.pi * 1.5 - .54, 17)
        radial = np.column_stack((np.cos(angle), np.zeros(len(angle)), np.sin(angle)))
        front = -.095
        back = .10
        points = [b.transform(radial * r + (0, y, 0), center, rot)
                  for r, y in ((radius, front), (inner, front), (radius, back), (inner, back))]
        of, inf, ob, inb = points
        for j in range(len(angle) - 1):
            k = j + 1
            out = rot @ b.unit(radial[j] + radial[k])
            self.face((of[j], of[k], inf[k], inf[j]), -rot[:, 1], hue, .2)
            self.face((ob[j], ob[k], inb[k], inb[j]), rot[:, 1], hue, .15)
            self.face((of[j], of[k], ob[k], ob[j]), out, hue, .25)
            self.face((inf[j], inf[k], inb[k], inb[j]), -out, hue, .13)
        for j in (0, -1):
            normal = np.cross(radial[j], Y_AXIS) * (1 if j == 0 else -1)
            self.face((of[j], inf[j], inb[j], ob[j]), rot @ normal, hue, .18)


def tube(self, center, radius, height, base, rot=IDENTITY, sides=24, **kw):
    b.Render.tube(self, center, radius, height, base, rot=rot, sides=sides * MESH, **kw)


Render.tube = tube


def dip(t, start, span):
    p = (t - start) / span
    return math.sin(math.pi * p) ** 2 if 0 < p < 1 else 0.


def contour(points, width):
    points = np.asarray(points)
    heading = np.gradient(points, axis=0)
    normal = np.column_stack((-heading[:, 1], heading[:, 0]))
    normal *= (width / (2 * np.linalg.norm(normal, axis=1)))[:, None]
    return points + normal, points - normal


def cheek_disc(render, center, rot, x, height, w, h, color):
    angle = np.arange(24) * TAU / 24
    edge = np.column_stack((x + w * np.cos(angle), height + h * np.sin(angle)))
    face_print(render, edge, center, rot, color)


def face_print(r, xz, center, rot, ink):
    xz = np.asarray(xz)
    offsets = np.column_stack((xz[:, 0], -np.sqrt(.459 ** 2 - xz[:, 0] ** 2) - .012, xz[:, 1]))
    normal = b.unit((xz[:, 0].mean(), -.459, 0))
    r.face(b.transform(offsets, center, rot), rot @ normal, ink, .035)


def face_mark(r, points, width, center, rot, ink=INK):
    top, bottom = contour(points, width)
    for i in range(len(top) - 1):
        face_print(r, [top[i], top[i+1], bottom[i+1], bottom[i]], center, rot, ink)


def front_print(r, points, body, rot, color, depth=-.362):
    local = [(x, depth, z) for x, z in points]
    r.face(b.transform(local, body, rot), -rot[:, 1], color, .04)


def chest_mark(r, lines, width, body, rot, color, depth=-.366):
    for line in lines:
        top, bottom = contour(line, width)
        for i in range(len(top) - 1):
            front_print(r, [top[i], top[i+1], bottom[i+1], bottom[i]], body, rot, color, depth)


def cap(r, hp, head_rot, hue, visor):
    r.dome(hp((0, -.002, .243)), (.50, .481, .313), head_rot, hue, sides=38, tiers=8)
    r.tube(hp((0, .002, .229)), .50, .086, hue, rot=head_rot, sides=44, bevel=.022, sheen=.20, aspect=.962)
    brim = [(x, y) for x, y in ((-.43, -.27), (-.38, -.49), (-.23, -.62), (-.08, -.682),
                                (.09, -.689), (.27, -.643), (.405, -.52), (.438, -.272))]
    for elevation, sign in ((.207, -1), (.263, 1)):
        points = [(x, y, elevation + .08 * (x / .45) ** 2) for x, y in brim]
        r.face([hp(p) for p in points], head_rot[:, 2] * sign, visor, .2)
    for (x, y), (xx, yy) in zip(brim, brim[1:]):
        points = [(u, v, z + .08 * (u / .45) ** 2)
                  for u, v, z in ((x, y, .207), (xx, yy, .207), (xx, yy, .263), (x, y, .263))]
        n = b.unit((yy - y, x - xx, -.08))
        r.face([hp(p) for p in points], head_rot @ n, visor, .22)
    r.tube(hp((0, 0, .553)), .068, .055, visor, rot=head_rot, sides=20, bevel=.014)


def hair(r, hp, head_rot):
    hair = b.rgb('5d3527')
    gloss = b.rgb('744431')
    r.dome(hp((0, .063, .124)), (.506, .48, .42), head_rot, hair, sides=36, tiers=9)
    for x, z, tilt in ((-.332, .255, .55), (-.145, .365, .40), (.055, .417, .13),
                       (.245, .377, -.3), (.391, .277, -.38)):
        r.dome(hp((x, -.283, z)), (.151, .174, .156), head_rot @ b.ry(tilt),
               gloss if tilt > .3 else hair, low=-1.05, sides=20, tiers=6, shine=.13)
    for x in (-.398, .398):
        r.dome(hp((x, .032, .097)), (.121, .311, .260), head_rot, hair,
               low=-1.03, sides=20, tiers=6, shine=.15)


def jet_helmet(r, hp, head_rot, light):
    shell = b.rgb('7946c3')
    dark = b.rgb('44256e')
    r.dome(hp((0, .036, .293)), (.547, .511, .352), head_rot, shell, sides=44, tiers=9)
    r.box(hp((0, .250, .048)), (.926, .443, .588), shell, .077, rot=head_rot, sheen=.22)
    r.box(hp((0, -.389, .29)), (.849, .214, .113), shell, .053, rot=head_rot, sheen=.27)
    r.box(hp((0, -.493, .311)), (.677, .054, .041), light, .015, rot=head_rot, sheen=.24)
    for side in (-1, 1):
        r.box(hp((side * .432, -.148, .061)), (.24, .472, .395), shell, .064, rot=head_rot, sheen=.21)
        outward = head_rot @ b.ry(side * math.pi / 2)
        r.tube(hp((side * .534, -.035, .045)), .142, .098, dark, rot=outward, sides=24, bevel=.016)
        r.tube(hp((side * .59, -.035, .045)), .083, .043, light, rot=outward, sides=24, bevel=.012)


def beanie(r, hp, head_rot, hue, dark):
    r.dome(hp((0, .012, .238)), (.511, .489, .350), head_rot, hue, sides=36, tiers=8, shine=.17)
    r.tube(hp((0, .012, .261)), .526, .169, dark, rot=head_rot, sides=48, aspect=.958, bevel=.027)
    for a in np.arange(32) * TAU / 32:
        pos = (.510 * math.cos(a), .490 * math.sin(a) + .012, .255)
        r.box(hp(pos), (.036, .04, .104), hue, .015, rot=head_rot @ b.rz(a))
    r.tube(hp((0, .002, .576)), .082, .072, hue, rot=head_rot, sides=24, bevel=.019)


def blueprint(r, grip, rot):
    mat = b.rgb('354f92')
    page = b.rgb('a7dbff')
    edge = b.rgb('234475')
    r.box(grip + rot @ (0, .016, .215), (.48, .10, .54), mat, .027, rot=rot, sheen=.18)
    r.box(grip + rot @ (0, -.042, .214), (.403, .019, .464), page, .013, rot=rot)
    line = [
        [(-.145, .193), (-.145, .321), (.036, .321), (.036, .217), (.142, .217), (.142, .364)],
        [(-.14, .12), (.103, .12)], [(-.14, .066), (.016, .066)]
    ]
    chest_mark(r, line, .017, grip, rot, edge, -.054)
    r.box(grip + rot @ (0, -.055, .429), (.142, .043, .050), CREAM, .009, rot=rot)


def tile(r, grip, rot, light):
    r.box(grip + rot @ (0, -.016, .18), (.36, .20, .222), b.rgb('ffbc4a'), .032, rot=rot, sheen=.25)
    for x in (-.084, .084):
        r.tube(grip + rot @ (x, -.016, .298), .053, .055, CREAM, rot=rot, sides=20, bevel=.009)
    r.box(grip + rot @ (0, -.123, .18), (.235, .025, .087), b.rgb('976227'), .016, rot=rot)
    r.box(grip + rot @ (.060, -.14, .181), (.037, .021, .037), light, .008, rot=rot)


def make_stage():
    global VIEW_X
    yy, xx = np.ogrid[:H, :W]
    falloff = np.exp(-((xx - W * .46) / (W * .80)) ** 2 - ((yy - H * .24) / (H * .76)) ** 2)
    bg = b.rgb('dce3ef') + falloff[:, :, None] * (b.rgb('fbfafc') - b.rgb('dce3ef'))
    r = Render(np.uint8(bg))
    for a in CAST:
        VIEW_X = a['x'] * K
        r.shade(.10, .16, 124, 19, SHADOW, .17, -.08)
        color = b.rgb(a['base'])
        r.box((0, 0, -.071), (2.35, 1.405, .158), color, .042, rot=b.rz(.13), sheen=.13)
        for x, y in ((-.94, -.39), (.92, -.38), (-.94, .32), (.92, .37)):
            center = b.rz(.13) @ (x, y, .033)
            r.tube(center, .080, .069, color, sides=22, bevel=.012, sheen=.17)
    return r.pixels, r.depth


def figure(r, a, t):
    global VIEW_X
    VIEW_X = a['x'] * K
    name = a['name']
    body_color, accent, legs, dark, light = [b.rgb(a[k]) for k in ('body', 'accent', 'legs', 'dark', 'light')]
    start = a['start']
    gesture = dip(t, start, 1.60)
    ripple = math.sin((t - start) * TAU * 1.75) * gesture
    visible = dip(t, start + .21, 1.08)
    # A bust icon is cropped tight, so the flyer only bobs there instead of lifting out of frame.
    hover = .275 * visible * (.3 if MODE == 'animate' else 1) if name == 'Antigravity' else 0.
    step = .043 * visible if name != 'Antigravity' else 0.
    idle = .021 * math.sin(t * TAU / DURATION + a['x'] / 360)
    yaw = b.rz(.16 + .082 * ripple)
    lean = (a['side'] * -.111 * gesture) + idle
    body_rot = yaw @ b.ry(lean) @ b.rx(-.059 * visible)
    hip_height = 1.057 + hover + .10 * step
    body = np.array((.038 * lean, .048, hip_height + .42))
    def bp(p):
        return body + body_rot @ p

    r.shade(.12, .11, 82 + 33 * hover, 25 + 23 * hover, SHADOW, .29 - .43 * hover)
    for side in (-1, 1):
        lift = step if side == a['side'] else 0.
        foot = yaw @ (side * .287, -.094 + .085 * gesture * (side == a['side']), .178 + lift + hover)
        foot_rot = yaw @ b.rx(-.16 * visible if side == a['side'] else 0.) @ b.ry(side * .028)
        shoe = b.rgb('d9974a') if side == 1 and name == 'Codex' else legs
        r.box(foot - (0, 0, .124), (.52, .633, .083), dark, .02, rot=foot_rot)
        r.box(foot, (.52, .648, .286), shoe, .038, rot=foot_rot, sheen=.19)
        pant = yaw @ (side * .289, .023, .55 + hover + lift * .60)
        leg_rot = yaw @ b.rx(-.072 * visible * (side == a['side']))
        r.box(pant, (.503, .485, .616), legs, .047, rot=leg_rot, sheen=.17)
        joint = yaw @ (side * .292, .026, .836 + hover)
        r.tube(joint, .247, .503, legs, rot=yaw @ b.ry(math.pi / 2), sides=30, bevel=.025)
        if name == 'Antigravity':
            r.box(pant + yaw @ (0, -.233, -.18), (.305, .061, .043), light, .011, rot=yaw)
        if name == 'pi':
            r.box(pant + yaw @ (.111, -.226, .14), (.18, .054, .184), body_color, .013, rot=yaw)

    r.box(bp((0., -.004, -.468)), (1.123, .603, .193), legs, .056, rot=body_rot, sheen=.17)
    r.tapered(body, (1.163, .714, .954), body_color, body_rot, shrink=.214)
    if name == 'Codex':
        front_print(r, [(-.236, .407), (.236, .407), (.113, .217), (-.11, .217)], body, body_rot, dark)
        chest_mark(r, [[(-.046, .34), (-.162, .227), (-.046, .121)],
                       [(.048, .34), (.163, .227), (.048, .121)]],
                   .027, body, body_rot, light)
        chest_mark(r, [[(-.437, -.16), (-.256, -.166)], [(.261, -.168), (.426, -.159)]],
                   .037, body, body_rot, accent)
        r.box(bp((.272, -.365, .131)), (.154, .025, .071), b.rgb('fbc479'), .013, rot=body_rot)
    elif name == 'Claude Code':
        front_print(r, [(-.199, .407), (.193, .407), (.076, .066), (-.075, .066)], body, body_rot, light)
        front_print(r, [(-.387, .362), (-.283, .389), (.366, -.302), (.248, -.371)], body, body_rot, dark, -.368)
        r.box(bp((.249, -.397, -.255)), (.26, .12, .186), b.rgb('a55737'), .027, rot=body_rot, sheen=.14)
        r.box(bp((.249, -.465, -.211)), (.213, .030, .052), b.rgb('efaa69'), .009, rot=body_rot)
        chest_mark(r, [[(-.371, -.10), (-.231, -.10)], [(.233, .172), (.357, .172)]],
                   .027, body, body_rot, light)
    elif name == 'Antigravity':
        front_print(r, [(-.339, .31), (-.03, .366), (.339, .312), (.249, .09), (.026, .025), (-.24, .093)],
                    body, body_rot, dark)
        chest_mark(r, [[(-.184, .148), (0, .258), (.184, .148)], [(-.116, .077), (0, .138), (.116, .077)]],
                   .031, body, body_rot, light)
        r.box(bp((0, .40, .012)), (.78, .353, .682), dark, .079, rot=body_rot)
        for side in (-1, 1):
            r.tube(bp((side * .412, .385, -.035)), .168, .60, accent,
                   rot=body_rot, sides=26, bevel=.032, sheen=.22)
            r.tube(bp((side * .412, .385, -.329)), .143, .135, light,
                   rot=body_rot, sides=22, bevel=.025, sheen=.2)
            if hover > .035:
                plume = bp((side * .476, .369, -.37 - .55 * hover))
                r.dome(plume, (.093, .092, .35 * hover), body_rot, light, low=-math.pi / 2,
                       sides=18, tiers=6, shine=.20)
                r.dome(plume + body_rot @ (side * .037, .011, -.59 * hover),
                       (.051, .056, .14 * hover), body_rot, WHITE,
                       low=-math.pi / 2, sides=16, tiers=5, shine=.18)
    else:
        front_print(r, [(-.312, .258), (.312, .258), (.391, -.373), (-.391, -.373)],
                    body, body_rot, dark)
        chest_mark(r, [[(-.274, .407), (-.211, .189)], [(.274, .407), (.211, .189)]],
                   .071, body, body_rot, accent)
        front_print(r, [(-.165, -.078), (.165, -.078), (.137, -.225), (-.137, -.225)],
                    body, body_rot, accent, -.367)
        for x in (-.209, .209):
            r.tube(bp((x, -.375, .214)), .036, .036, light, rot=body_rot @ b.rx(math.pi / 2),
                   sides=18, bevel=.009)

    for side in (-1, 1):
        active = side == a['side']
        position = bp((side * .492, .018, .256))
        angle = -side * (.243 + (.73 * gesture + .27 * ripple if active else .086 * gesture))
        shoulder_rot = body_rot @ b.ry(angle) @ b.rx(-.19 - (.21 * visible if active else 0))
        def ap(p):
            return position + shoulder_rot @ p
        r.dome(ap((0, 0, .018)), (.177, .184, .19), shoulder_rot, accent, low=-.96,
               sides=22, tiers=6, shine=.20)
        r.tapered(ap((side * .015, -.033, -.197)), (.326, .343, .468), accent,
                  shoulder_rot @ b.rx(-.09), shrink=-.04, bevel=.046)
        r.box(ap((side * .011, -.047, -.409)), (.265, .296, .116), body_color, .037,
              rot=shoulder_rot, sheen=.18)
        hand_pos = ap((side * .010, -.049, -.528))
        r.tube(ap((side * .010, -.049, -.467)), .100, .114, GOLD, rot=shoulder_rot, sides=22, bevel=.016)
        hand_rot = shoulder_rot @ b.ry(side * -.175)
        r.claw(hand_pos, hand_rot)

        if not active:
            continue
        spread = .20 if name == 'Codex' else .33
        prop_rot = body_rot @ b.ry(side * (.20 + spread * gesture + .20 * ripple)) @ b.rx(-.09)
        prop_grip = hand_pos + prop_rot @ (0, -.073, -.011)
        if name == 'Codex':
            r.wrench(prop_grip + prop_rot @ (0, 0, .246), prop_rot)
            r.box(prop_grip + prop_rot @ (0, -.026, -.036), (.178, .125, .22), accent,
                  .028, rot=prop_rot, sheen=.22)
        elif name == 'Claude Code':
            blueprint(r, prop_grip, prop_rot)
        elif name == 'pi':
            tile(r, prop_grip, prop_rot, light)

    r.tube(bp((0, .001, .497)), .192, .173, GOLD_SHADOW, rot=body_rot, sides=28, bevel=.022)
    head_rot = body_rot @ b.ry(a['side'] * -.090 * gesture) @ b.rx(.10 * visible - .046 * idle) @ b.rz(.085)
    head = bp((0, .001, .918))
    def hp(p):
        return head + head_rot @ p

    r.tube(head, .459, .716, GOLD, rot=head_rot, sides=56, bevel=.060, sheen=.24)
    squint = max(dip(t, (start + 1.38) % (DURATION - .24), .19), dip(t, (start + 3.54) % (DURATION - .24), .22))
    for side in (-1, 1):
        eye_x = side * .177 + a['side'] * .018 * visible
        cheek_disc(r, head, head_rot, eye_x, .023, .045, .065 * (1 - .83 * squint), INK)
        if squint < .47:
            cheek_disc(r, head, head_rot, eye_x - .013, .045 * (1 - squint),
                       .0125, .015 * (1 - squint), CREAM)
        if name in ('Codex', 'Claude Code', 'pi'):
            lift = (side == a['side']) * .018 * gesture
            face_mark(r, [(eye_x + x, z + lift) for x, z in
                         ((-.064, .119), (-.023, .141), (.020, .140), (.058, .125))],
                      .020, head, head_rot)
    x = np.linspace(-.127, .127, 17)
    z = -.123 + (.062 + .015 * gesture) * (x / .127) ** 2
    if name == 'pi':
        z = z + x * .22
    if name == 'Antigravity' and hover > .025:
        cheeks = np.column_stack((x, z + .018))
        chin = np.column_stack((x[::-1], (z - .045 * visible * (1 - (x / .14) ** 2))[::-1]))
        face_print(r, np.vstack((cheeks, chin)), head, head_rot, INK)
    else:
        face_mark(r, np.column_stack((x, z)), .027, head, head_rot)
    if name == 'Claude Code':
        frames_color = b.rgb('6a442c')
        angles = np.linspace(0, TAU, 31)
        for side in (-1, 1):
            rim = np.column_stack((side * .179 + .079 * np.cos(angles), .015 + .081 * np.sin(angles)))
            face_mark(r, rim, .015, head, head_rot, frames_color)
        face_mark(r, [(-.103, .027), (-.051, .049), (.046, .049), (.103, .027)],
                  .016, head, head_rot, frames_color)
    if name in ('Claude Code', 'pi'):
        for side in (-1, 1):
            for x, z in ((.259, -.045), (.283, -.066), (.31, -.042)):
                cheek_disc(r, head, head_rot, side * x, z, .012, .012, NOSE)

    if name == 'Codex':
        cap(r, hp, head_rot, b.rgb('454baf'), b.rgb('6458c8'))
        r.box(hp((0, -.480, .333)), (.198, .050, .085), light, .021,
              rot=head_rot @ b.rx(.13), sheen=.18)
    elif name == 'Claude Code':
        hair(r, hp, head_rot)
    elif name == 'Antigravity':
        jet_helmet(r, hp, head_rot, light)
    else:
        beanie(r, hp, head_rot, body_color, dark)
        r.box(hp((.133, -.474, .269)), (.186, .052, .104), light, .021,
              rot=head_rot @ b.rz(.22), sheen=.16)


def label_font():
    try:
        return ImageFont.truetype('/System/Library/Fonts/Avenir Next.ttc', 26, index=5)
    except OSError:
        return ImageFont.load_default(size=26)


LABEL_FONT = label_font()


def downsample(pixels):
    h, w = pixels.shape[0] // K, pixels.shape[1] // K
    return pixels[:h * K, :w * K].reshape(h, K, w, K, -1).astype(np.float32).mean(axis=(1, 3))


def finalize(pixels):
    frame = Image.fromarray(np.uint8(np.round(downsample(pixels))))
    d = ImageDraw.Draw(frame)
    for a in CAST:
        d.text((a['x'], 487), a['name'], font=LABEL_FONT, fill='#2b2c49', anchor='mt')
    return frame


def frame_at(t, scene, depth):
    r = Render(scene, depth)
    for a in CAST:
        figure(r, a, t)
    return finalize(r.pixels)


ICON_SIZE = 512
ANIM_SIZE = 256
ANIM_FPS = 10  # head tilts and blinks are slow; half the frame rate halves the file
ICON_POSE = 5.0  # every gesture window is closed here, so each agent stands at rest holding its prop


def icon(a, t=ICON_POSE, box=None, size=ICON_SIZE):
    r = Render(np.zeros((H, W, 3), dtype=np.uint8))
    figure(r, dict(a, x=OUT_W / 2), t)
    cover = np.isfinite(r.depth)
    rgba = np.dstack((np.where(cover[:, :, None], r.pixels, 0), np.uint8(cover) * 255))
    if box is None:
        ys, _ = np.nonzero(cover)
        top, bottom = ys.min(), ys.max()
        centre = np.nonzero(cover[top:top + (bottom - top) // 4].any(axis=0))[0].mean()
        side = int((bottom - top) * .5)
        pad = int(side * .06)
        box = (int(centre - side / 2), top - pad, int(centre + side / 2), top - pad + side)
    # Pillow resamples RGBA with premultiplied alpha, so the big-to-small LANCZOS step is the anti-aliasing.
    return Image.fromarray(rgba, 'RGBA').crop(box).resize((size, size), Image.LANCZOS), box


def icon_sheet(icons):
    sizes = (128, 64, 32)
    sheet = Image.new('RGBA', (len(icons) * 152 + 16, 16 + sum(sizes) + 16 * len(sizes)), (245, 246, 250, 255))
    y = 16
    for size in sizes:
        for i, img in enumerate(icons):
            small = img.resize((size, size), Image.LANCZOS)
            sheet.alpha_composite(small, (16 + i * 152 + (128 - size) // 2, y))
        y += size + 16
    return sheet


def slug(a):
    return a['name'].lower().replace(' ', '-')


scene, depth = (None, None) if MODE in ('icons', 'animate') else make_stage()
if MODE == 'animate':
    out = WORK.parent / 'icons'
    out.mkdir(exist_ok=True)
    for a in CAST:
        _, box = icon(a)  # framing from the rest pose keeps every frame on the same crop
        frames = [icon(a, i / ANIM_FPS, box, ANIM_SIZE)[0] for i in range(round(DURATION * ANIM_FPS))]
        frames[0].save(out / f'{slug(a)}.webp', save_all=True, append_images=frames[1:],
                       duration=1000 // ANIM_FPS, loop=0, quality=75, method=4)
elif MODE == 'icons':
    out = WORK.parent / 'icons'
    out.mkdir(exist_ok=True)
    rendered = []
    for a in CAST:
        img, _ = icon(a)
        img.save(out / f'{slug(a)}.png', optimize=True)
        rendered.append(img)
    icon_sheet(rendered).save(out / 'sheet.png')
elif MODE == 'preview':
    for index, t in enumerate((0.0, 1.86, 2.85, 3.92)):
        frame_at(t, scene, depth).save(WORK / f'preview-{index}.png')
else:
    frames = WORK / 'frames-final'
    frames.mkdir(exist_ok=True)
    for idx in range(int(sys.argv[2]), int(sys.argv[3])):
        frame_at(idx / FPS, scene, depth).save(frames / f'{idx:03}.png', compress_level=1)
