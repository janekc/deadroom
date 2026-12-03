"""Extract room layouts (pieces, collision solids, spawn markers) into JSON.
usage: python3 -I maps.py <tooldir> <swf> <decompiled_dir>"""
import sys, os, json, struct, math
sys.path.insert(0, sys.argv[1])
import swfparse as sp

swf, outdir = sys.argv[2], sys.argv[3]
hdr, data, pos = sp.load(swf)
st = json.load(open(os.path.join(outdir, "swf_structure.json")))
ex = {int(k): v for k, v in st["exports"].items()}
chars = {int(k): v for k, v in st["chars"].items()}
sprites = {int(k): v for k, v in st["sprites"].items()}

# shape bounds (twips)
bounds = {}


def walk(pos, end):
    for code, p, ln in sp.iter_tags(data, pos, end):
        if code == 39:
            walk(p + 4, p + ln)
        elif code in (2, 22, 32, 83, 46, 84, 11, 33, 37):
            cid = struct.unpack_from("<H", data, p)[0]
            r, _ = sp.read_rect(data, p + 2)
            bounds[cid] = r  # xmin,xmax,ymin,ymax


walk(pos, len(data))


def mat(m):
    if not m:
        return (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
    return (m["sx"], m["r0"], m["r1"], m["sy"], m["tx"], m["ty"])


def mul(A, B):
    """A applied after B: x' = A(B(x))"""
    a1, b1, c1, d1, tx1, ty1 = A
    a2, b2, c2, d2, tx2, ty2 = B
    return (a1 * a2 + c1 * b2, b1 * a2 + d1 * b2, a1 * c2 + c1 * d2, b1 * c2 + d1 * d2,
            a1 * tx2 + c1 * ty2 + tx1, b1 * tx2 + d1 * ty2 + ty1)


def app(M, x, y):
    a, b, c, d, tx, ty = M
    return (a * x + c * y + tx, b * x + d * y + ty)


def name(c):
    return ex.get(c, "%s#%d" % (chars.get(c, "?"), c))


def place_list(sid):
    """final display list of frame 1 of sprite sid"""
    fr = sprites.get(sid)
    if not fr:
        return []
    disp = {}
    for it in fr[0]:
        p = it.get("place")
        if p:
            d = p["depth"]
            if p.get("move") and d in disp:
                q = dict(disp[d]); q.update({k: v for k, v in p.items() if k != "move"})
                disp[d] = q
            else:
                disp[d] = dict(p)
    return [disp[d] for d in sorted(disp)]


def solid_rects(sid, M, acc):
    """collect world-space AABBs of World_Init_CollisionSolid inside sid under transform M"""
    for p in place_list(sid):
        c = p.get("char")
        if c is None:
            continue
        Mc = mul(M, mat(p.get("matrix")))
        if name(c) == "World_Init_CollisionSolid":
            # its shape bounds
            for q in place_list(c):
                b = bounds.get(q.get("char"))
                if b:
                    Mq = mul(Mc, mat(q.get("matrix")))
                    pts = [app(Mq, x, y) for x in (b[0], b[1]) for y in (b[2], b[3])]
                    xs = [x for x, _ in pts]; ys = [y for _, y in pts]
                    acc.append([round(min(xs) / 20, 2), round(min(ys) / 20, 2), round(max(xs) / 20, 2), round(max(ys) / 20, 2)])
        elif chars.get(c) == "sprite":
            solid_rects(c, Mc, acc)


def sprite_bounds(sid, M=(1, 0, 0, 1, 0, 0)):
    xs, ys = [], []
    for p in place_list(sid):
        c = p.get("char")
        Mc = mul(M, mat(p.get("matrix")))
        if chars.get(c) == "sprite":
            b = sprite_bounds(c, Mc)
            if b:
                xs += [b[0], b[2]]; ys += [b[1], b[3]]
        elif c in bounds:
            b = bounds[c]
            for x in (b[0], b[1]):
                for y in (b[2], b[3]):
                    X, Y = app(Mc, x, y); xs.append(X); ys.append(Y)
    if not xs:
        return None
    return (min(xs), min(ys), max(xs), max(ys))


rooms = {}
for cid, nm in sorted(ex.items()):
    if not nm.startswith("ROOM_"):
        continue
    room = {"name": nm, "pieces": [], "solids": [], "markers": [], "other": []}
    for p in place_list(cid):
        c = p.get("char")
        M = mat(p.get("matrix"))
        a, b, cc, d, tx, ty = M
        x, y = tx / 20, ty / 20
        rot = math.degrees(math.atan2(b, a))
        sx = math.hypot(a, b); sy = math.hypot(cc, d)
        n = name(c)
        entry = {"type": n, "x": round(x, 2), "y": round(y, 2), "rot": round(rot, 2)}
        if abs(sx - 1) > 1e-3 or abs(sy - 1) > 1e-3:
            entry["scale"] = [round(sx, 4), round(sy, 4)]
        if p.get("name"):
            entry["inst"] = p["name"]
        if n.startswith("Piece."):
            room["pieces"].append(entry)
            solid_rects(c, M, room["solids"])
        elif n.startswith("World_Init_"):
            if n == "World_Init_CollisionSolid":
                solid_rects_acc = []
                for q in place_list(c):
                    bb = bounds.get(q.get("char"))
                    if bb:
                        Mq = mul(M, mat(q.get("matrix")))
                        pts = [app(Mq, X, Y) for X in (bb[0], bb[1]) for Y in (bb[2], bb[3])]
                        room["solids"].append([round(min(t[0] for t in pts) / 20, 2), round(min(t[1] for t in pts) / 20, 2), round(max(t[0] for t in pts) / 20, 2), round(max(t[1] for t in pts) / 20, 2)])
            else:
                room["markers"].append(entry)
        else:
            sb = sprite_bounds(c, M) if chars.get(c) == "sprite" else None
            if sb:
                entry["bounds_px"] = [round(v / 20, 1) for v in sb]
            entry["depth"] = p["depth"]
            room["other"].append(entry)
    rooms[nm] = room

# reference sizes of solid shape and pieces
info = {
    "collision_solid_shape_bounds_px": [v / 20 for v in bounds.get(place_list([k for k, v in ex.items() if v == "World_Init_CollisionSolid"][0])[0]["char"])],
    "piece_solids_local_px": {},
}
for cid, nm in ex.items():
    if nm.startswith("Piece."):
        acc = []
        solid_rects(cid, (1, 0, 0, 1, 0, 0), acc)
        info["piece_solids_local_px"][nm] = acc
os.makedirs(os.path.join(outdir, "maps"), exist_ok=True)
json.dump({"info": info, "rooms": rooms}, open(os.path.join(outdir, "maps", "rooms.json"), "w"), indent=1)
print(json.dumps(info, indent=1))
for nm, r in sorted(rooms.items()):
    from collections import Counter
    print(nm, "pieces", len(r["pieces"]), "solids", len(r["solids"]), Counter(m["type"] for m in r["markers"]), [(o["type"], o.get("bounds_px")) for o in r["other"]])
