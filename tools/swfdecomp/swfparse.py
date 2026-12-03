"""Minimal SWF container parser (stdlib only). Reads the SWF as data."""
import struct, zlib

TAG_NAMES = {
    0: "End", 1: "ShowFrame", 2: "DefineShape", 4: "PlaceObject", 5: "RemoveObject",
    6: "DefineBits", 7: "DefineButton", 8: "JPEGTables", 9: "SetBackgroundColor",
    10: "DefineFont", 11: "DefineText", 12: "DoAction", 13: "DefineFontInfo",
    14: "DefineSound", 15: "StartSound", 17: "DefineButtonSound", 18: "SoundStreamHead",
    19: "SoundStreamBlock", 20: "DefineBitsLossless", 21: "DefineBitsJPEG2",
    22: "DefineShape2", 23: "DefineButtonCxform", 24: "Protect", 26: "PlaceObject2",
    28: "RemoveObject2", 32: "DefineShape3", 33: "DefineText2", 34: "DefineButton2",
    35: "DefineBitsJPEG3", 36: "DefineBitsLossless2", 37: "DefineEditText",
    39: "DefineSprite", 43: "FrameLabel", 45: "SoundStreamHead2", 46: "DefineMorphShape",
    48: "DefineFont2", 56: "ExportAssets", 57: "ImportAssets", 58: "EnableDebugger",
    59: "DoInitAction", 60: "DefineVideoStream", 61: "VideoFrame", 62: "DefineFontInfo2",
    64: "EnableDebugger2", 65: "ScriptLimits", 66: "SetTabIndex", 69: "FileAttributes",
    70: "PlaceObject3", 71: "ImportAssets2", 73: "DefineFontAlignZones",
    74: "CSMTextSettings", 75: "DefineFont3", 77: "Metadata", 78: "DefineScalingGrid",
    83: "DefineShape4", 84: "DefineMorphShape2", 86: "DefineSceneAndFrameLabelData",
    88: "DefineFontName",
}


class Bits:
    def __init__(self, data, pos=0):
        self.data = data
        self.pos = pos  # byte pos
        self.bit = 0

    def ub(self, n):
        v = 0
        for _ in range(n):
            byte = self.data[self.pos]
            v = (v << 1) | ((byte >> (7 - self.bit)) & 1)
            self.bit += 1
            if self.bit == 8:
                self.bit = 0
                self.pos += 1
        return v

    def sb(self, n):
        if n == 0:
            return 0
        v = self.ub(n)
        if v & (1 << (n - 1)):
            v -= 1 << n
        return v

    def fb(self, n):
        return self.sb(n) / 65536.0

    def align(self):
        if self.bit:
            self.bit = 0
            self.pos += 1


def read_rect(data, pos):
    b = Bits(data, pos)
    n = b.ub(5)
    xmin, xmax, ymin, ymax = (b.sb(n) for _ in range(4))
    b.align()
    return (xmin, xmax, ymin, ymax), b.pos


def read_matrix(data, pos):
    b = Bits(data, pos)
    m = {"sx": 1.0, "sy": 1.0, "r0": 0.0, "r1": 0.0}
    if b.ub(1):
        n = b.ub(5)
        m["sx"] = b.fb(n)
        m["sy"] = b.fb(n)
    if b.ub(1):
        n = b.ub(5)
        m["r0"] = b.fb(n)
        m["r1"] = b.fb(n)
    n = b.ub(5)
    m["tx"] = b.sb(n)
    m["ty"] = b.sb(n)
    b.align()
    return m, b.pos


def read_cxform_alpha(data, pos):
    b = Bits(data, pos)
    has_add = b.ub(1)
    has_mul = b.ub(1)
    n = b.ub(4)
    cx = {}
    if has_mul:
        cx["mul"] = [b.sb(n) for _ in range(4)]
    if has_add:
        cx["add"] = [b.sb(n) for _ in range(4)]
    b.align()
    return cx, b.pos


def read_cstr(data, pos):
    end = data.index(b"\x00", pos)
    raw = data[pos:end]
    try:
        s = raw.decode("utf-8")
    except UnicodeDecodeError:
        s = raw.decode("latin-1")
    return s, end + 1


def load(path):
    raw = open(path, "rb").read()
    sig = raw[:3]
    version = raw[3]
    flen = struct.unpack_from("<I", raw, 4)[0]
    if sig == b"CWS":
        body = zlib.decompress(raw[8:])
    elif sig == b"FWS":
        body = raw[8:]
    else:
        raise ValueError("unsupported signature %r" % sig)
    data = raw[:8] + body
    rect, pos = read_rect(data, 8)
    fps_lo, fps_hi = data[pos], data[pos + 1]
    frame_count = struct.unpack_from("<H", data, pos + 2)[0]
    pos += 4
    hdr = {
        "signature": sig.decode(), "version": version, "file_length": flen,
        "rect_twips": rect,
        "width_px": (rect[1] - rect[0]) / 20, "height_px": (rect[3] - rect[2]) / 20,
        "fps": fps_hi + fps_lo / 256.0, "frame_count": frame_count,
    }
    return hdr, data, pos


def iter_tags(data, pos, end=None):
    if end is None:
        end = len(data)
    while pos < end:
        cl = struct.unpack_from("<H", data, pos)[0]
        pos += 2
        code, length = cl >> 6, cl & 0x3F
        if length == 0x3F:
            length = struct.unpack_from("<I", data, pos)[0]
            pos += 4
        yield code, pos, length
        pos += length
        if code == 0:
            break
