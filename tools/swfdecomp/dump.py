"""Walk the SWF and write decompiled AS + disassembly + placement data into an output dir.
usage: python3 -I dump.py <tooldir> <swf> <outdir>"""
import sys, os, struct, json
sys.path.insert(0, sys.argv[1])
import swfparse as sp
import avm1, deobf

swf, outdir = sys.argv[2], sys.argv[3]
hdr, data, pos = sp.load(swf)
dec = avm1.Decompiler(data)

exports = {}
for code, p, ln in sp.iter_tags(data, pos):
    if code == 56:
        n = struct.unpack_from("<H", data, p)[0]; q = p + 2
        for _ in range(n):
            cid = struct.unpack_from("<H", data, q)[0]
            name, q = sp.read_cstr(data, q + 2)
            exports[cid] = name


def w(path, text):
    full = os.path.join(outdir, path)
    os.makedirs(os.path.dirname(full), exist_ok=True)
    with open(full, "w") as f:
        f.write(text)


def safe(s):
    return "".join(c if c.isalnum() or c in "._-" else "_" for c in s)


def decomp(start, end):
    try:
        return "\n".join(deobf.deobfuscate(data, start, end)) + "\n"
    except Exception as ex:  # keep going, record failure
        import traceback
        return "// DECOMPILE FAILED: %r\n// %s\n" % (ex, traceback.format_exc().replace("\n", "\n// "))


def disasm(start, end):
    try:
        return "\n".join(avm1.disasm(data, start, end)) + "\n"
    except Exception as ex:
        return "// DISASM FAILED %r\n" % ex


chars = {}      # id -> kind
sprites = {}    # id -> list of frames: list of placements
counter = {"doaction": 0, "initaction": 0, "clipaction": 0, "button": 0}

EVT = ["keyUp", "keyDown", "mouseUp", "mouseDown", "mouseMove", "unload", "enterFrame", "load",
       "dragOver", "rollOut", "rollOver", "releaseOutside", "release", "press", "initialize", "data",
       "_r1", "_r2", "_r3", "_r4", "_r5", "construct", "keyPress", "dragOut"]


def evname(flags):
    # flags u32 read little-endian from bytes b0 b1 b2 b3 ; spec bit order MSB-first per byte
    b = [(flags >> (8 * i)) & 0xFF for i in range(4)]
    names = []
    order = [
        (0, 7, "keyUp"), (0, 6, "keyDown"), (0, 5, "mouseUp"), (0, 4, "mouseDown"),
        (0, 3, "mouseMove"), (0, 2, "unload"), (0, 1, "enterFrame"), (0, 0, "load"),
        (1, 7, "dragOver"), (1, 6, "rollOut"), (1, 5, "rollOver"), (1, 4, "releaseOutside"),
        (1, 3, "release"), (1, 2, "press"), (1, 1, "initialize"), (1, 0, "data"),
        (2, 2, "construct"), (2, 1, "keyPress"), (2, 0, "dragOut"),
    ]
    for (byte, bit, n) in order:
        if b[byte] & (1 << bit):
            names.append(n)
    return names


def walk(pos, end, owner):
    frame = 0
    frames = [[]]
    label = None
    for code, p, ln in sp.iter_tags(data, pos, end):
        if code == 1:
            frame += 1
            frames.append([])
        elif code == 39:
            sid, fc = struct.unpack_from("<HH", data, p)
            chars[sid] = "sprite"
            sprites[sid] = walk(p + 4, p + ln, sid)
        elif code in (2, 22, 32, 83):
            chars[struct.unpack_from("<H", data, p)[0]] = "shape"
        elif code in (14,):
            chars[struct.unpack_from("<H", data, p)[0]] = "sound"
        elif code in (11, 33, 37):
            chars[struct.unpack_from("<H", data, p)[0]] = "text"
        elif code in (46, 84):
            chars[struct.unpack_from("<H", data, p)[0]] = "morph"
        elif code in (6, 20, 21, 35, 36):
            chars[struct.unpack_from("<H", data, p)[0]] = "bitmap"
        elif code == 34:
            bid = struct.unpack_from("<H", data, p)[0]
            chars[bid] = "button"
            # DefineButton2: id, flags u8, actionOffset u16, characters..., actions
            aoff = struct.unpack_from("<H", data, p + 3)[0]
            if aoff:
                q = p + 3 + aoff
                out = []
                while True:
                    csize, cond = struct.unpack_from("<HH", data, q)
                    astart = q + 4
                    aend = q + csize if csize else p + ln
                    out.append("// condition 0x%04x\n" % cond + decomp(astart, aend))
                    if not csize:
                        break
                    q += csize
                counter["button"] += 1
                w("buttons/button_%d.as" % bid, "\n".join(out))
        elif code == 12:
            name = "root" if owner is None else (exports.get(owner) or "sprite_%d" % owner)
            fn = "frames/%s/frame_%03d.as" % (safe(name), frame + 1)
            counter["doaction"] += 1
            w(fn, decomp(p, p + ln))
        elif code == 59:
            sid = struct.unpack_from("<H", data, p)[0]
            name = exports.get(sid, "sprite_%d" % sid)
            if name.startswith("__Packages."):
                fn = "classes/" + name[len("__Packages."):].replace(".", "/") + ".as"
            else:
                fn = "initactions/%s.as" % safe(name)
            counter["initaction"] += 1
            w(fn, decomp(p + 2, p + ln))
        elif code == 43:
            label, _ = sp.read_cstr(data, p)
            frames[-1].append({"label": label})
        elif code in (26, 70):
            fl = data[p]
            q = p + 1
            fl2 = 0
            if code == 70:
                fl2 = data[q]; q += 1
            depth = struct.unpack_from("<H", data, q)[0]; q += 2
            pl = {"depth": depth, "move": bool(fl & 1)}
            if code == 70 and (fl2 & 0x08 or (fl2 & 0x10 and fl & 0x02)):
                cn, q = sp.read_cstr(data, q); pl["class"] = cn
            if fl & 0x02:
                pl["char"] = struct.unpack_from("<H", data, q)[0]; q += 2
            if fl & 0x04:
                m, q = sp.read_matrix(data, q); pl["matrix"] = m
            if fl & 0x08:
                cx, q = sp.read_cxform_alpha(data, q); pl["cxform"] = cx
            if fl & 0x10:
                pl["ratio"] = struct.unpack_from("<H", data, q)[0]; q += 2
            if fl & 0x20:
                nm, q = sp.read_cstr(data, q); pl["name"] = nm
            if fl & 0x40:
                pl["clipdepth"] = struct.unpack_from("<H", data, q)[0]; q += 2
            if code == 70:
                if fl2 & 0x01:
                    nf = data[q]; q += 1
                    # skip filters: not needed, abort parse of further fields
                    pl["filters"] = nf
                    q = None
                if q is not None and fl2 & 0x02:
                    pl["blend"] = data[q]; q += 1
                if q is not None and fl2 & 0x04:
                    pl["cacheAsBitmap"] = data[q]; q += 1
            if fl & 0x80 and q is not None:
                q += 2  # reserved
                q += 4  # all event flags (SWF6+)
                acts = []
                while True:
                    ef = struct.unpack_from("<I", data, q)[0]; q += 4
                    if ef == 0:
                        break
                    asz = struct.unpack_from("<I", data, q)[0]; q += 4
                    astart = q
                    if ef & (1 << 17):  # keyPress (byte2 bit1)
                        astart += 1
                    acts.append({"events": evname(ef), "start": astart, "end": q + asz})
                    q += asz
                pl["clipactions"] = []
                for ca in acts:
                    counter["clipaction"] += 1
                    oname = "root" if owner is None else (exports.get(owner) or "sprite_%d" % owner)
                    fn = "clipactions/%s/f%03d_d%d_%s.as" % (safe(oname), frame + 1, depth, "_".join(ca["events"]))
                    w(fn, "// onClipEvent(%s) on %s\n" % (", ".join(ca["events"]), pl.get("name", "")) + decomp(ca["start"], ca["end"]))
                    pl["clipactions"].append(fn)
            frames[-1].append({"place": pl})
        elif code == 28:
            frames[-1].append({"remove": struct.unpack_from("<H", data, p)[0]})
        elif code == 15:
            frames[-1].append({"startsound": struct.unpack_from("<H", data, p)[0]})
    if not frames[-1]:
        frames.pop()
    return frames


root = walk(pos, len(data), None)
meta = {
    "header": hdr,
    "exports": {str(k): v for k, v in sorted(exports.items())},
    "chars": {str(k): v for k, v in sorted(chars.items())},
    "root_frames": root,
    "sprites": {str(k): v for k, v in sorted(sprites.items())},
    "counts": counter,
}
w("swf_structure.json", json.dumps(meta, indent=1))
print(json.dumps(hdr), counter)
