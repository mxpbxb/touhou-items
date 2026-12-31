"""The wrench's laser turrets: Mekanism Turrets' four (x3r, LGPL-3.0) in Kappa colours, each cut into
base, head and gun and standing on a Kappa Cell; and the Kappa Alloy that is thrown.
usage: turret_models.py <mekanism_turrets assets> <kappa_tech assets> <out assets/thkaguyamod_native> <folder of png_io.py>"""
import colorsys, json, os, shutil, sys
A, K, OUT, UP = sys.argv[1:5]
sys.path.insert(0, UP)
import png_io as up
T, M = OUT + '/textures/block', OUT + '/models/block'
for d in (T, M):
    os.makedirs(d, exist_ok=True)
NS = 'thkaguyamod_native:block/'

def kappa(q):
    r, g, b, a = q
    if a == 0:
        return (0, 0, 0, 0)
    h, s, v = colorsys.rgb_to_hsv(r / 255, g / 255, b / 255)
    if s > 0.2:  # its tier's colour: the cells' green
        r, g, b = colorsys.hsv_to_rgb(0.385, 0.62, min(1, v * 1.15))
    else:  # its steel: the alloy's teal
        r, g, b = colorsys.hsv_to_rgb(0.505, 0.42, min(1, v * 1.25))
    return (round(r * 255), round(g * 255), round(b * 255), a)

def dump(name, d):
    json.dump(d, open(f'{M}/{name}.json', 'w'), separators=(',', ':'))

CELLS = ['kappa_cell', 'upgraded_kappa_cell', 'giga_kappa_cell', 'giga_kappa_cell']
for c in dict.fromkeys(CELLS):
    shutil.copyfile(f'{K}/textures/block/{c}.png', f'{T}/turret_{c}.png')
for n, t in enumerate(('basic', 'advanced', 'elite', 'ultimate'), 1):
    w, h, px = up.rd(f'{A}/textures/block/{t}_laser_turret.png')
    up.wr(f'{T}/turret_{n}.png', w, h, [[kappa(q) for q in r] for r in px])
    parts = {'base': [], 'head': [], 'gun': []}
    for e in json.load(open(f'{A}/models/item/{t}_laser_turret.json'))['elements']:
        a, b = e['from'], e['to']
        gun = a[1] >= 6 and a[0] >= 4.5 and b[0] <= 11.5
        faces = {k: {**f, 'texture': '#0'} for k, f in e['faces'].items()}
        parts['gun' if gun else 'base' if b[1] <= 2 else 'head'].append({'from': a, 'to': b, 'faces': faces})
    full = {f: {'uv': [0, 0, 16, 16], 'texture': '#1'} for f in ('north', 'south', 'east', 'west', 'up', 'down')}
    parts['base'].append({'from': [3, -10, 3], 'to': [13, 0, 13], 'faces': full})
    for k, e in parts.items():
        tex = {'0': f'{NS}turret_{n}', 'particle': f'{NS}turret_{n}'}
        if k == 'base':
            tex['1'] = f'{NS}turret_{CELLS[n - 1]}'
        dump(f'turret_{n}_{k}', {'textures': tex, 'elements': e})
# The alloy: its picture, a square in the middle, as a thin plate.
w, h, px = up.rd(f'{K}/textures/item/kappa_alloy.png')
shutil.copyfile(f'{K}/textures/item/kappa_alloy.png', f'{T}/thrown_kappa_alloy.png')
on = [(x, y) for y in range(h) for x in range(w) if px[y][x][3] > 8]
x0, x1, y0, y1 = min(p[0] for p in on), max(p[0] for p in on) + 1, min(p[1] for p in on), max(p[1] for p in on) + 1
assert w == h and len(on) == (x1 - x0) * (y1 - y0), 'a full square'
s, p = 16 / w, 16 / w
x0, x1, y0, y1 = x0 * s, x1 * s, y0 * s, y1 * s
uv = lambda *v: {'uv': list(v), 'texture': '#0'}
dump('thrown_kappa_alloy', {'textures': {'0': NS + 'thrown_kappa_alloy', 'particle': NS + 'thrown_kappa_alloy'}, 'elements': [{
    'from': [x0, 16 - y1, 7.25], 'to': [x1, 16 - y0, 8.75], 'faces': {
        'south': uv(x0, y0, x1, y1), 'north': uv(x1, y0, x0, y1), 'west': uv(x0, y0, x0 + p, y1), 'east': uv(x1 - p, y0, x1, y1),
        'up': uv(x0, y0, x1, y0 + p), 'down': uv(x0, y1 - p, x1, y1)}}]})
