#!/usr/bin/env python3
"""Build the radar map's bundled US borders and place labels.

Inputs (download, unzip, pass the folder):
  US Census cartographic boundary files 2023 (public domain):
    https://www2.census.gov/geo/tiger/GENZ2023/shp/cb_2023_us_county_500k.zip
    https://www2.census.gov/geo/tiger/GENZ2023/shp/cb_2023_us_place_500k.zip
  Natural Earth 1:10m populated places (public domain):
    https://naciscdn.org/naturalearth/10m/cultural/ne_10m_populated_places_simple.zip

Outputs (crates/radar/data):
  us_admin.bin   "TNE1" lines (same format as natural_earth_50m.bin), kind 4 = county,
                 kind 5 = city limits; Douglas–Peucker simplified, shared county edges
                 kept once.
  places.bin     "TPL1", then per place: u8 min zoom, i32 lat·1e5, i32 lon·1e5, u8 name
                 length, UTF-8 name. Sorted by min zoom (biggest places first).

Usage: python3 -I make_admin.py SRC_DIR OUT_DIR
"""
import struct, sys, os, math

def read_dbf(path):
    b = open(path, 'rb').read()
    n, hlen, rlen = struct.unpack('<IHH', b[4:12])
    fields, off = [], 32
    while b[off] != 0x0D:
        name = b[off:off + 11].split(b'\0')[0].decode()
        fields.append((name, b[off + 11:off + 12].decode(), b[off + 16]))
        off += 32
    rows = []
    for i in range(n):
        r = b[hlen + i * rlen + 1: hlen + (i + 1) * rlen]
        d, p = {}, 0
        for name, t, ln in fields:
            v = r[p:p + ln].decode('utf-8', 'replace').strip()
            d[name] = float(v) if t in 'NF' and v not in ('', '*' * ln) else v
            p += ln
        rows.append(d)
    return rows

def read_shp(path):
    """Polygons → list of rings; points → (x, y)."""
    b = open(path, 'rb').read()
    out, off = [], 100
    while off < len(b):
        _, clen = struct.unpack('>II', b[off:off + 8])
        rec = b[off + 8: off + 8 + clen * 2]
        off += 8 + clen * 2
        st = struct.unpack('<i', rec[:4])[0]
        if st == 1:
            out.append(struct.unpack('<dd', rec[4:20]))
        elif st in (5, 15):
            nparts, npts = struct.unpack('<ii', rec[36:44])
            parts = list(struct.unpack('<%di' % nparts, rec[44:44 + 4 * nparts])) + [npts]
            p0 = 44 + 4 * nparts
            pts = [struct.unpack('<dd', rec[p0 + 16 * i: p0 + 16 * i + 16]) for i in range(npts)]
            out.append([pts[parts[k]:parts[k + 1]] for k in range(nparts)])
        else:
            out.append(None)
    return out

def dp(pts, tol):
    if len(pts) < 3: return pts
    keep = [False] * len(pts); keep[0] = keep[-1] = True
    stack = [(0, len(pts) - 1)]
    while stack:
        a, z = stack.pop()
        (ax, ay), (zx, zy) = pts[a], pts[z]
        dx, dy = zx - ax, zy - ay
        L = math.hypot(dx, dy) or 1e-12
        best, bi = -1, -1
        for i in range(a + 1, z):
            d = abs(dy * (pts[i][0] - ax) - dx * (pts[i][1] - ay)) / L
            if d > best: best, bi = d, i
        if best > tol:
            keep[bi] = True; stack += [(a, bi), (bi, z)]
    return [p for p, k in zip(pts, keep) if k]

def edges_once(polys):
    """Split rings into chains so an edge shared by two polygons is drawn once."""
    q = lambda p: (round(p[0], 5), round(p[1], 5))
    count = {}
    for rings in polys:
        for r in rings:
            for a, b in zip(r, r[1:]):
                k = tuple(sorted((q(a), q(b))))
                count[k] = count.get(k, 0) + 1
    seen, chains = set(), []
    for rings in polys:
        for r in rings:
            cur = []
            for a, b in zip(r, r[1:]):
                k = tuple(sorted((q(a), q(b))))
                if k in seen:
                    if len(cur) > 1: chains.append(cur)
                    cur = []; continue
                seen.add(k)
                if not cur: cur = [a]
                cur.append(b)
            if len(cur) > 1: chains.append(cur)
    return chains

def zz(v): return (v << 1) ^ (v >> 63)
def varint(v, out):
    while True:
        b = v & 0x7F; v >>= 7
        if v: out.append(b | 0x80)
        else: out.append(b); return

def write_lines(path, layers):
    out = bytearray(b'TNE1')
    n = 0
    for kind, lines in layers:
        for l in lines:
            if len(l) < 2: continue
            out.append(kind); out += struct.pack('<I', len(l))
            px = py = 0
            for x, y in l:
                ix, iy = round(x * 1000), round(y * 1000)
                varint(zz(ix - px), out); varint(zz(iy - py), out)
                px, py = ix, iy
            n += 1
    open(path, 'wb').write(out)
    return n, len(out)

def main(src, dst):
    j = lambda *p: os.path.join(src, *p)
    county = read_shp(j('cb_2023_us_county_500k', 'cb_2023_us_county_500k.shp'))
    place_shp = read_shp(j('cb_2023_us_place_500k', 'cb_2023_us_place_500k.shp'))
    place_dbf = read_dbf(j('cb_2023_us_place_500k', 'cb_2023_us_place_500k.dbf'))
    # City limits: incorporated places only (LSAD 25 city, 43 town, 47 village,
    # 21 borough...; CDPs (57) are statistical, not borders), at least 2 km².
    cities = [s for s, d in zip(place_shp, place_dbf) if s and d.get('LSAD') != '57' and float(d.get('ALAND') or 0) > 2e6]
    tol = 0.0015  # ≈ 150 m: under a pixel at zoom 9
    cl = [dp(c, tol) for c in edges_once([c for c in county if c])]
    pl = [dp(r, tol) for rings in cities for r in rings]
    n, size = write_lines(os.path.join(dst, 'us_admin.bin'), [(4, cl), (5, pl)])
    print(f'us_admin.bin: {n} lines, {size // 1024} KB')

    # Labels. Natural Earth (world, ranked) first, then US places NE lacks.
    labels = []
    ne_shp = read_shp(j('ne_places', 'ne_10m_populated_places_simple.shp'))
    ne_dbf = read_dbf(j('ne_places', 'ne_10m_populated_places_simple.dbf'))
    for (x, y), d in zip(ne_shp, ne_dbf):
        sr = int(d.get('scalerank') or 10)
        labels.append((max(3, min(10, 3 + sr // 2)), y, x, d['name']))
    def centroid(rings):
        r = max(rings, key=len)
        return sum(p[1] for p in r) / len(r), sum(p[0] for p in r) / len(r)
    for s, d in zip(place_shp, place_dbf):
        if not s or d.get('LSAD') == '57': continue
        a = float(d.get('ALAND') or 0) / 1e6
        mz = 7 if a > 300 else 8 if a > 60 else 9 if a > 15 else 10 if a > 3 else 11
        lat, lon = centroid(s)
        labels.append((mz, lat, lon, d['NAME']))
    # Drop a name already placed within ~10 km (NE and Census both list big cities).
    labels.sort(key=lambda l: l[0])
    kept, grid = [], {}
    for l in labels:
        k = (round(l[1] * 10), round(l[2] * 10))
        near = [grid.get((k[0] + a, k[1] + b), ()) for a in (-1, 0, 1) for b in (-1, 0, 1)]
        if any(l[3] == m for g in near for m in g): continue
        grid.setdefault(k, []).append(l[3]); kept.append(l)
    out = bytearray(b'TPL1')
    for mz, lat, lon, name in kept:
        nb = name.encode()[:255]
        out += struct.pack('<Bii', mz, round(lat * 1e5), round(lon * 1e5)) + bytes([len(nb)]) + nb
    open(os.path.join(dst, 'places.bin'), 'wb').write(out)
    print(f'places.bin: {len(kept)} places, {len(out) // 1024} KB')

if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2])
