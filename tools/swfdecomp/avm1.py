"""AVM1 (ActionScript 1/2) disassembler + structuring decompiler. Stdlib only."""
import struct

OPS = {
    0x00: "End", 0x04: "NextFrame", 0x05: "PrevFrame", 0x06: "Play", 0x07: "Stop",
    0x08: "ToggleQuality", 0x09: "StopSounds", 0x0A: "Add", 0x0B: "Subtract",
    0x0C: "Multiply", 0x0D: "Divide", 0x0E: "Equals", 0x0F: "Less", 0x10: "And",
    0x11: "Or", 0x12: "Not", 0x13: "StringEquals", 0x14: "StringLength",
    0x15: "StringExtract", 0x17: "Pop", 0x18: "ToInteger", 0x1C: "GetVariable",
    0x1D: "SetVariable", 0x20: "SetTarget2", 0x21: "StringAdd", 0x22: "GetProperty",
    0x23: "SetProperty", 0x24: "CloneSprite", 0x25: "RemoveSprite", 0x26: "Trace",
    0x27: "StartDrag", 0x28: "EndDrag", 0x29: "StringLess", 0x2A: "Throw",
    0x2B: "CastOp", 0x2C: "ImplementsOp", 0x30: "RandomNumber", 0x31: "MBStringLength",
    0x32: "CharToAscii", 0x33: "AsciiToChar", 0x34: "GetTime", 0x35: "MBStringExtract",
    0x36: "MBCharToAscii", 0x37: "MBAsciiToChar", 0x3A: "Delete", 0x3B: "Delete2",
    0x3C: "DefineLocal", 0x3D: "CallFunction", 0x3E: "Return", 0x3F: "Modulo",
    0x40: "NewObject", 0x41: "DefineLocal2", 0x42: "InitArray", 0x43: "InitObject",
    0x44: "TypeOf", 0x45: "TargetPath", 0x46: "Enumerate", 0x47: "Add2", 0x48: "Less2",
    0x49: "Equals2", 0x4A: "ToNumber", 0x4B: "ToString", 0x4C: "PushDuplicate",
    0x4D: "StackSwap", 0x4E: "GetMember", 0x4F: "SetMember", 0x50: "Increment",
    0x51: "Decrement", 0x52: "CallMethod", 0x53: "NewMethod", 0x54: "InstanceOf",
    0x55: "Enumerate2", 0x60: "BitAnd", 0x61: "BitOr", 0x62: "BitXor", 0x63: "BitLShift",
    0x64: "BitRShift", 0x65: "BitURShift", 0x66: "StrictEquals", 0x67: "Greater",
    0x68: "StringGreater", 0x69: "Extends",
    0x81: "GotoFrame", 0x83: "GetURL", 0x87: "StoreRegister", 0x88: "ConstantPool",
    0x8A: "WaitForFrame", 0x8B: "SetTarget", 0x8C: "GoToLabel", 0x8D: "WaitForFrame2",
    0x8E: "DefineFunction2", 0x8F: "Try", 0x94: "With", 0x96: "Push", 0x99: "Jump",
    0x9A: "GetURL2", 0x9B: "DefineFunction", 0x9D: "If", 0x9E: "Call", 0x9F: "GotoFrame2",
}

PROPS = ["_x", "_y", "_xscale", "_yscale", "_currentframe", "_totalframes", "_alpha",
         "_visible", "_width", "_height", "_rotation", "_target", "_framesloaded", "_name",
         "_droptarget", "_url", "_highquality", "_focusrect", "_soundbuftime", "_quality",
         "_xmouse", "_ymouse"]


def cstr(data, pos):
    end = data.index(b"\x00", pos)
    raw = data[pos:end]
    try:
        s = raw.decode("utf-8")
    except UnicodeDecodeError:
        s = raw.decode("latin-1")
    return s, end + 1


class Action:
    __slots__ = ("off", "op", "name", "args", "size", "end")

    def __repr__(self):
        return "%d:%s%r" % (self.off, self.name, self.args)


def fmt_num(v):
    if isinstance(v, float):
        if v != v:
            return "NaN"
        if v == int(v) and abs(v) < 1e15:
            return str(int(v))
        r = repr(v)
        return r
    return str(v)


def parse_actions(data, start, end, pool_holder):
    """Linear parse of actions in [start,end). DefineFunction bodies are parsed recursively
    and the function action's `end` skips over them."""
    acts = []
    pos = start
    while pos < end:
        a = Action()
        a.off = pos
        op = data[pos]
        a.op = op
        a.name = OPS.get(op, "Unknown_%02X" % op)
        pos += 1
        ln = 0
        if op >= 0x80:
            ln = struct.unpack_from("<H", data, pos)[0]
            pos += 2
        body = pos
        pos += ln
        a.args = ()
        if op == 0x96:
            vals = []
            q = body
            while q < body + ln:
                t = data[q]; q += 1
                if t == 0:
                    s, q = cstr(data, q); vals.append(("str", s))
                elif t == 1:
                    vals.append(("num", struct.unpack_from("<f", data, q)[0])); q += 4
                elif t == 2:
                    vals.append(("null", None))
                elif t == 3:
                    vals.append(("undef", None))
                elif t == 4:
                    vals.append(("reg", data[q])); q += 1
                elif t == 5:
                    vals.append(("bool", bool(data[q]))); q += 1
                elif t == 6:
                    b = data[q + 4:q + 8] + data[q:q + 4]
                    vals.append(("num", struct.unpack("<d", b)[0])); q += 8
                elif t == 7:
                    vals.append(("num", struct.unpack_from("<i", data, q)[0])); q += 4
                elif t == 8:
                    vals.append(("const", data[q])); q += 1
                elif t == 9:
                    vals.append(("const", struct.unpack_from("<H", data, q)[0])); q += 2
                else:
                    vals.append(("bad", t)); break
            a.args = tuple(vals)
        elif op == 0x88:
            n = struct.unpack_from("<H", data, body)[0]
            q = body + 2
            pool = []
            for _ in range(n):
                s, q = cstr(data, q); pool.append(s)
            a.args = (pool,)
        elif op in (0x99, 0x9D):
            off = struct.unpack_from("<h", data, body)[0]
            a.args = (pos + off,)
        elif op == 0x87:
            a.args = (data[body],)
        elif op in (0x81,):
            a.args = (struct.unpack_from("<H", data, body)[0],)
        elif op == 0x83:
            u, q = cstr(data, body); t, q = cstr(data, q); a.args = (u, t)
        elif op in (0x8B, 0x8C):
            s, _ = cstr(data, body); a.args = (s,)
        elif op == 0x9A:
            a.args = (data[body],)
        elif op == 0x9F:
            fl = data[body]
            bias = struct.unpack_from("<H", data, body + 1)[0] if fl & 2 else 0
            a.args = (fl & 1, bias)
        elif op == 0x94:
            sz = struct.unpack_from("<H", data, body)[0]
            a.args = (pos + sz,)
        elif op == 0x9B:
            name, q = cstr(data, body)
            np_ = struct.unpack_from("<H", data, q)[0]; q += 2
            params = []
            for _ in range(np_):
                s, q = cstr(data, q); params.append(s)
            csz = struct.unpack_from("<H", data, q)[0]
            bstart = pos
            pos = bstart + csz
            a.args = (name, [(0, p) for p in params], 0, 0, (bstart, pos))
        elif op == 0x8E:
            name, q = cstr(data, body)
            np_ = struct.unpack_from("<H", data, q)[0]; q += 2
            regc = data[q]; q += 1
            flags = struct.unpack_from("<H", data, q)[0]; q += 2
            params = []
            for _ in range(np_):
                r = data[q]; q += 1
                s, q = cstr(data, q); params.append((r, s))
            csz = struct.unpack_from("<H", data, q)[0]
            bstart = pos
            pos = bstart + csz
            a.args = (name, params, regc, flags, (bstart, pos))
        elif op == 0x8F:
            fl = data[body]
            tsz, csz, fsz = struct.unpack_from("<HHH", data, body + 1)
            q = body + 7
            if fl & 4:
                creg = ("reg", data[q])
            else:
                s, q = cstr(data, q); creg = ("var", s)
            tstart = pos
            a.args = (fl, tsz, csz, fsz, creg, tstart)
            # try body continues inline; we leave the bytes to be parsed as normal actions
        elif op in (0x8A,):
            a.args = struct.unpack_from("<HB", data, body)
        elif op == 0x8D:
            a.args = (data[body],)
        a.size = pos - a.off
        a.end = pos
        acts.append(a)
        if op == 0x00 and pos >= end:
            break
    return acts


# ---------------------------------------------------------------------------
# Decompiler

PREC = {"atom": 20, "member": 19, "call": 19, "new": 18, "unary": 15, "mul": 13,
        "add": 12, "shift": 11, "rel": 10, "eq": 9, "band": 8, "bxor": 7, "bor": 6,
        "land": 5, "lor": 4, "cond": 3, "assign": 2, "seq": 1}


class E:

    def __init__(self, s, p="atom", lit=None):
        self.s = s
        self.p = PREC[p] if isinstance(p, str) else p
        self.lit = lit  # python literal value if constant

    def __str__(self):
        return self.s


def par(e, p):
    p = PREC[p] if isinstance(p, str) else p
    return "(" + e.s + ")" if e.p < p else e.s


def quote(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\r", "\\r").replace("\t", "\\t") + '"'


def is_ident(s):
    import re
    return bool(re.match(r"^[A-Za-z_$][A-Za-z0-9_$]*$", s))


def binop(a, b, op, p, rassoc=False):
    pv = PREC[p]
    return E("%s %s %s" % (par(a, pv), op, par(b, pv + 1)), p)


def negate(e):
    s = e.s
    if s.startswith("!") and e.p >= PREC["unary"]:
        inner = s[1:]
        if inner.startswith("(") and inner.endswith(")") and balanced(inner[1:-1]):
            inner = inner[1:-1]
            return E(inner, "seq")
        return E(inner, "unary")
    return E("!" + par(e, "unary"), "unary")


def balanced(s):
    d = 0
    instr = False
    esc = False
    for ch in s:
        if instr:
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                instr = False
            continue
        if ch == '"':
            instr = True
        elif ch == "(":
            d += 1
        elif ch == ")":
            d -= 1
            if d < 0:
                return False
    return d == 0


class DecompileError(Exception):
    pass


class Ctx:
    def __init__(self, pool, regnames):
        self.pool = pool
        self.regnames = regnames


class Decompiler:
    def __init__(self, data):
        self.data = data

    # -- public
    def decompile(self, start, end, pool=None, regnames=None, indent=0):
        acts = parse_actions(self.data, start, end, None)
        ctx = Ctx(list(pool or []), dict(regnames or {}))
        lines = []
        self.block(acts, 0, len(acts), ctx, [], lines, indent)
        return lines

    # -- helpers
    def idx_of(self, acts, off, lo, hi):
        for i in range(lo, hi + 1):
            if i < len(acts) and acts[i].off == off:
                return i
            if i == len(acts) and (len(acts) == 0 or acts[-1].end == off):
                return i
        # off equals end of range
        if hi <= len(acts) and (hi == len(acts) and acts and acts[-1].end == off):
            return hi
        if hi < len(acts) and acts[hi].off == off:
            return hi
        return None

    def reg(self, ctx, r):
        return ctx.regnames.get(r, "r%d" % r)

    def pushval(self, ctx, t, v):
        if t == "str":
            return E(quote(v), "atom", v)
        if t == "num":
            s = fmt_num(v)
            return E(s, "atom" if not s.startswith("-") else "unary", v)
        if t == "null":
            return E("null", "atom", None)
        if t == "undef":
            return E("undefined", "atom", None)
        if t == "reg":
            return E(self.reg(ctx, v))
        if t == "bool":
            return E("true" if v else "false", "atom", v)
        if t == "const":
            s = ctx.pool[v] if v < len(ctx.pool) else "<const%d>" % v
            return E(quote(s), "atom", s)
        return E("<bad>")

    def name_of(self, e):
        """Convert a name expression (string literal) to identifier text."""
        if isinstance(e.lit, str) and e.s.startswith('"'):
            return e.lit
        return None

    def member(self, obj, prop):
        n = self.name_of(prop)
        if n is not None and is_ident(n):
            return E("%s.%s" % (par(obj, "member"), n), "member")
        return E("%s[%s]" % (par(obj, "member"), prop.s), "member")

    def var(self, nm):
        n = self.name_of(nm)
        if n is not None:
            if is_ident(n):
                return E(n)
            return E("eval(%s)" % nm.s, "call")
        return E("eval(%s)" % nm.s, "call")

    def func_text(self, a, ctx, indent):
        name, params, regc, flags, (bstart, bend) = a.args
        regnames = {}
        if a.op == 0x8E:
            r = 1
            # flags low byte: bit0 PreloadThis,1 SuppressThis,2 PreloadArgs,3 SuppressArgs,
            # 4 PreloadSuper,5 SuppressSuper,6 PreloadRoot,7 PreloadParent ; high bit0 PreloadGlobal
            fl = flags
            hi = (fl >> 8) & 0xFF
            lo = fl & 0xFF
            # Spec: UB[1] PreloadParent, PreloadRoot, SuppressSuper, PreloadSuper,
            #       SuppressArguments, PreloadArguments, SuppressThis, PreloadThis (first byte MSB->LSB)
            # stored little-endian u16 => first byte is low byte
            if lo & 0x01:
                regnames[r] = "this"; r += 1
            if lo & 0x04:
                regnames[r] = "arguments"; r += 1
            if lo & 0x10:
                regnames[r] = "super"; r += 1
            if lo & 0x40:
                regnames[r] = "_root"; r += 1
            if lo & 0x80:
                regnames[r] = "_parent"; r += 1
            if hi & 0x01:
                regnames[r] = "_global"; r += 1
            for (pr, pn) in params:
                if pr:
                    regnames[pr] = pn
        else:
            regnames = {}
        # inherit nothing from outer registers (functions have own register file for DF2)
        if a.op == 0x9B:
            regnames = dict(ctx.regnames)
        pnames = [pn for (_, pn) in params]
        body = self.decompile(bstart, bend, ctx.pool, regnames, indent + 1)
        head = "function %s(%s)" % (name, ", ".join(pnames)) if name else "function(%s)" % ", ".join(pnames)
        return head, body

    # -- core structuring
    def block(self, acts, i, j, ctx, stack, out, ind, allow_value=False):
        """Decompile acts[i:j]. Appends statements to out. Returns stack."""
        pad = "    " * ind
        k = i
        while k < j:
            a = acts[k]
            op = a.op
            nm = a.name
            try:
                # ---- short circuit && / ||  : PushDuplicate [Not] If L ; Pop ; ... ; L:
                if op == 0x4C and k + 2 < j:
                    n1 = acts[k + 1]
                    nn = 1
                    neg = False
                    if n1.op == 0x12:
                        neg = True
                        nn = 2
                    ifa = acts[k + nn] if k + nn < j else None
                    if ifa is not None and ifa.op == 0x9D and k + nn + 1 < j and acts[k + nn + 1].op == 0x17:
                        t = self.idx_of(acts, ifa.args[0], k + nn + 1, j)
                        if t is not None and t > k + nn + 1:
                            left = stack.pop()
                            sub = []
                            st = self.block(acts, k + nn + 2, t, ctx, [], sub, ind)
                            if len(st) == 1 and not sub:
                                right = st[0]
                                if neg:
                                    stack.append(binop(left, right, "&&", "land"))
                                else:
                                    stack.append(binop(left, right, "||", "lor"))
                                k = t
                                continue
                            stack.append(left)
                # ---- If
                if op == 0x9D:
                    cond = stack.pop() if stack else E("<cond?>")
                    target = a.args[0]
                    t = self.idx_of(acts, target, k + 1, j)
                    if t is not None and t > k:
                        # forward branch: block acts[k+1:t] executes when cond false
                        last = acts[t - 1] if t - 1 > k else None
                        if last is not None and last.op == 0x99:
                            jt = last.args[0]
                            # while loop: jump back to before/at the If
                            if jt <= a.off:
                                hdr = self.idx_of(acts, jt, i, k)
                                body = []
                                self.block(acts, k + 1, t - 1, ctx, [], body, ind + 1)
                                out.append(pad + "while (%s) {" % negate(cond).s)
                                out.extend(body)
                                out.append(pad + "}")
                                k = t
                                continue
                            e = self.idx_of(acts, jt, t, j)
                            if e is not None and e >= t:
                                # if/else or ternary
                                tb, eb = [], []
                                st1 = self.block(acts, k + 1, t - 1, ctx, list(stack), tb, ind + 1)
                                st2 = self.block(acts, t, e, ctx, list(stack), eb, ind + 1)
                                if not tb and not eb and len(st1) == len(stack) + 1 and len(st2) == len(stack) + 1:
                                    # ternary: false-branch is fallthrough (st1)
                                    stack.append(E("%s ? %s : %s" % (par(cond, "lor"), par(st2[-1], "assign"), par(st1[-1], "assign")), "cond"))
                                    k = e
                                    continue
                                out.append(pad + "if (%s) {" % negate(cond).s)
                                out.extend(tb)
                                if eb:
                                    if len(eb) >= 1 and eb[0].startswith(pad + "    if (") and self._single_stmt(eb, pad + "    "):
                                        out.append(pad + "} else " + eb[0][len(pad) + 4:])
                                        out.extend([l[4:] for l in eb[1:]])
                                    else:
                                        out.append(pad + "} else {")
                                        out.extend(eb)
                                        out.append(pad + "}")
                                else:
                                    out.append(pad + "}")
                                k = e
                                continue
                        tb = []
                        st1 = self.block(acts, k + 1, t, ctx, list(stack), tb, ind + 1)
                        out.append(pad + "if (%s) {" % negate(cond).s)
                        out.extend(tb)
                        out.append(pad + "}")
                        k = t
                        continue
                    # backward or out-of-range: do..while or goto
                    if target <= a.off:
                        out.append(pad + "if (%s) goto L%d; // loop" % (cond.s, target))
                    else:
                        out.append(pad + "if (%s) goto L%d;" % (cond.s, target))
                    k += 1
                    continue
                if op == 0x99:
                    target = a.args[0]
                    if k + 1 == j and target == acts[j - 1].end and False:
                        pass
                    out.append(pad + ("break; // goto L%d" % target if target > a.off else "continue; // goto L%d" % target))
                    k += 1
                    continue
                self.simple(a, acts, ctx, stack, out, pad, ind)
            except IndexError:
                out.append(pad + "// <stack underflow at %d %s>" % (a.off, nm))
            k += 1
        return stack

    def _single_stmt(self, lines, pad):
        # true if lines form exactly one statement starting at lines[0] with given pad
        depth = 0
        for n, l in enumerate(lines):
            if not l.startswith(pad):
                return False
            rest = l[len(pad):]
            if n > 0 and depth == 0:
                if rest.startswith(" ") or rest.startswith("}"):
                    pass
                else:
                    return False
            depth += l.count("{") - l.count("}")
        return depth == 0

    def simple(self, a, acts, ctx, stack, out, pad, ind):
        op = a.op
        pop = stack.pop
        push = stack.append
        if op == 0x88:
            ctx.pool[:] = a.args[0]
        elif op == 0x96:
            for (t, v) in a.args:
                push(self.pushval(ctx, t, v))
        elif op == 0x17:
            e = pop()
            out.append(pad + e.s + ";")
        elif op == 0x1C:
            push(self.var(pop()))
        elif op == 0x1D:
            v = pop(); n = pop()
            nm = self.name_of(n)
            lhs = nm if nm and is_ident(nm) else "set(%s)" % n.s
            out.append(pad + "%s = %s;" % (lhs, v.s))
        elif op == 0x4E:
            p = pop(); o = pop()
            push(self.member(o, p))
        elif op == 0x4F:
            v = pop(); p = pop(); o = pop()
            out.append(pad + "%s = %s;" % (self.member(o, p).s, v.s))
        elif op == 0x87:
            r = a.args[0]
            v = stack[-1]
            rn = self.reg(ctx, r)
            if v.s != rn:
                out.append(pad + "%s = %s;" % (rn, v.s))
            stack[-1] = E(rn)
        elif op == 0x4C:
            v = stack[-1]
            push(v)
        elif op == 0x4D:
            a1 = pop(); b1 = pop(); push(a1); push(b1)
        elif op in (0x0A, 0x47):
            b = pop(); x = pop(); push(binop(x, b, "+", "add"))
        elif op == 0x21:
            b = pop(); x = pop(); push(binop(x, b, "add", "add"))
        elif op == 0x0B:
            b = pop(); x = pop(); push(binop(x, b, "-", "add"))
        elif op == 0x0C:
            b = pop(); x = pop(); push(binop(x, b, "*", "mul"))
        elif op == 0x0D:
            b = pop(); x = pop(); push(binop(x, b, "/", "mul"))
        elif op == 0x3F:
            b = pop(); x = pop(); push(binop(x, b, "%", "mul"))
        elif op in (0x0E, 0x49):
            b = pop(); x = pop(); push(binop(x, b, "==", "eq"))
        elif op == 0x66:
            b = pop(); x = pop(); push(binop(x, b, "===", "eq"))
        elif op == 0x13:
            b = pop(); x = pop(); push(binop(x, b, "eq", "eq"))
        elif op in (0x0F, 0x48):
            b = pop(); x = pop(); push(binop(x, b, "<", "rel"))
        elif op == 0x67:
            b = pop(); x = pop(); push(binop(x, b, ">", "rel"))
        elif op == 0x29:
            b = pop(); x = pop(); push(binop(x, b, "lt", "rel"))
        elif op == 0x68:
            b = pop(); x = pop(); push(binop(x, b, "gt", "rel"))
        elif op == 0x10:
            b = pop(); x = pop(); push(binop(x, b, "and", "land"))
        elif op == 0x11:
            b = pop(); x = pop(); push(binop(x, b, "or", "lor"))
        elif op == 0x12:
            push(negate(pop()))
        elif op == 0x60:
            b = pop(); x = pop(); push(binop(x, b, "&", "band"))
        elif op == 0x61:
            b = pop(); x = pop(); push(binop(x, b, "|", "bor"))
        elif op == 0x62:
            b = pop(); x = pop(); push(binop(x, b, "^", "bxor"))
        elif op == 0x63:
            b = pop(); x = pop(); push(binop(x, b, "<<", "shift"))
        elif op == 0x64:
            b = pop(); x = pop(); push(binop(x, b, ">>", "shift"))
        elif op == 0x65:
            b = pop(); x = pop(); push(binop(x, b, ">>>", "shift"))
        elif op == 0x50:
            x = pop(); push(binop(x, E("1"), "+", "add"))
        elif op == 0x51:
            x = pop(); push(binop(x, E("1"), "-", "add"))
        elif op == 0x18:
            push(E("int(%s)" % pop().s, "call"))
        elif op == 0x4A:
            push(E("Number(%s)" % pop().s, "call"))
        elif op == 0x4B:
            push(E("String(%s)" % pop().s, "call"))
        elif op == 0x44:
            push(E("typeof " + par(pop(), "unary"), "unary"))
        elif op == 0x54:
            c = pop(); o = pop(); push(binop(o, c, "instanceof", "rel"))
        elif op == 0x2B:
            o = pop(); c = pop(); push(E("%s(%s)" % (par(c, "call"), o.s), "call"))
        elif op == 0x30:
            push(E("random(%s)" % pop().s, "call"))
        elif op == 0x34:
            push(E("getTimer()", "call"))
        elif op == 0x14:
            push(E("length(%s)" % pop().s, "call"))
        elif op == 0x15:
            c = pop(); ix = pop(); s = pop(); push(E("substring(%s, %s, %s)" % (s.s, ix.s, c.s), "call"))
        elif op == 0x32:
            push(E("ord(%s)" % pop().s, "call"))
        elif op == 0x33:
            push(E("chr(%s)" % pop().s, "call"))
        elif op == 0x22:
            idx = pop(); tgt = pop()
            pi = int(idx.lit) if isinstance(idx.lit, (int, float)) else None
            pn = PROPS[pi] if pi is not None and 0 <= pi < len(PROPS) else idx.s
            push(E("getProperty(%s, %s)" % (tgt.s, pn), "call"))
        elif op == 0x23:
            v = pop(); idx = pop(); tgt = pop()
            pi = int(idx.lit) if isinstance(idx.lit, (int, float)) else None
            pn = PROPS[pi] if pi is not None and 0 <= pi < len(PROPS) else idx.s
            out.append(pad + "setProperty(%s, %s, %s);" % (tgt.s, pn, v.s))
        elif op == 0x3D:
            nm = pop(); n = pop()
            cnt = int(n.lit) if isinstance(n.lit, (int, float)) else 0
            args = [pop().s for _ in range(cnt)]
            fn = self.name_of(nm)
            fs = fn if fn and is_ident(fn) else "eval(%s)" % nm.s
            push(E("%s(%s)" % (fs, ", ".join(args)), "call"))
        elif op == 0x52:
            mn = pop(); o = pop(); n = pop()
            cnt = int(n.lit) if isinstance(n.lit, (int, float)) else 0
            args = [pop().s for _ in range(cnt)]
            if mn.lit is None and mn.s in ("undefined", ""):
                push(E("%s(%s)" % (par(o, "call"), ", ".join(args)), "call"))
            else:
                push(E("%s(%s)" % (self.member(o, mn).s, ", ".join(args)), "call"))
        elif op == 0x40:
            nm = pop(); n = pop()
            cnt = int(n.lit) if isinstance(n.lit, (int, float)) else 0
            args = [pop().s for _ in range(cnt)]
            fn = self.name_of(nm)
            fs = fn if fn else nm.s
            push(E("new %s(%s)" % (fs, ", ".join(args)), "new"))
        elif op == 0x53:
            mn = pop(); o = pop(); n = pop()
            cnt = int(n.lit) if isinstance(n.lit, (int, float)) else 0
            args = [pop().s for _ in range(cnt)]
            if mn.lit is None and mn.s in ("undefined", ""):
                push(E("new %s(%s)" % (par(o, "call"), ", ".join(args)), "new"))
            else:
                push(E("new %s(%s)" % (self.member(o, mn).s, ", ".join(args)), "new"))
        elif op == 0x42:
            n = pop()
            cnt = int(n.lit) if isinstance(n.lit, (int, float)) else 0
            push(E("[%s]" % ", ".join(pop().s for _ in range(cnt))))
        elif op == 0x43:
            n = pop()
            cnt = int(n.lit) if isinstance(n.lit, (int, float)) else 0
            items = []
            for _ in range(cnt):
                v = pop(); k_ = pop()
                items.append("%s: %s" % (k_.lit if isinstance(k_.lit, str) else k_.s, v.s))
            push(E("{%s}" % ", ".join(items)))
        elif op == 0x3C:
            v = pop(); n = pop()
            out.append(pad + "var %s = %s;" % (self.name_of(n) or n.s, v.s))
        elif op == 0x41:
            n = pop()
            out.append(pad + "var %s;" % (self.name_of(n) or n.s))
        elif op == 0x3A:
            p = pop(); o = pop(); push(E("delete %s" % self.member(o, p).s, "unary"))
        elif op == 0x3B:
            n = pop(); push(E("delete %s" % (self.name_of(n) or n.s), "unary"))
        elif op == 0x3E:
            v = pop()
            out.append(pad + ("return;" if v.s == "undefined" else "return %s;" % v.s))
        elif op == 0x2A:
            out.append(pad + "throw %s;" % pop().s)
        elif op == 0x26:
            out.append(pad + "trace(%s);" % pop().s)
        elif op == 0x69:
            sup = pop(); sub = pop()
            out.append(pad + "%s extends %s;" % (sub.s, sup.s))
        elif op == 0x2C:
            c = pop(); n = pop()
            cnt = int(n.lit) if isinstance(n.lit, (int, float)) else 0
            ifs = [pop().s for _ in range(cnt)]
            out.append(pad + "%s implements %s;" % (c.s, ", ".join(ifs)))
        elif op == 0x45:
            push(E("targetPath(%s)" % pop().s, "call"))
        elif op in (0x46, 0x55):
            o = pop()
            push(E("<enum-end>", "atom"))
            out.append(pad + "// for..in over %s:" % o.s)
            push(E("<enumerated %s>" % o.s))
        elif op in (0x8E, 0x9B):
            head, body = self.func_text(a, ctx, ind)
            if a.args[0]:
                out.append(pad + head + " {")
                out.extend(body)
                out.append(pad + "}")
            else:
                txt = head + " {\n" + "\n".join(body) + "\n" + pad + "}"
                push(E(txt))
        elif op == 0x07:
            out.append(pad + "stop();")
        elif op == 0x06:
            out.append(pad + "play();")
        elif op == 0x04:
            out.append(pad + "nextFrame();")
        elif op == 0x05:
            out.append(pad + "prevFrame();")
        elif op == 0x09:
            out.append(pad + "stopAllSounds();")
        elif op == 0x81:
            out.append(pad + "gotoAndStop(%d);" % (a.args[0] + 1))
        elif op == 0x8C:
            out.append(pad + "gotoAndStop(%s);" % quote(a.args[0]))
        elif op == 0x9F:
            out.append(pad + "%s(%s);" % ("gotoAndPlay" if a.args[0] else "gotoAndStop", pop().s))
        elif op == 0x83:
            out.append(pad + "getURL(%s, %s);" % (quote(a.args[0]), quote(a.args[1])))
        elif op == 0x9A:
            t = pop(); u = pop()
            out.append(pad + "getURL(%s, %s); // flags %d" % (u.s, t.s, a.args[0]))
        elif op == 0x8B:
            out.append(pad + "tellTarget(%s);" % quote(a.args[0]))
        elif op == 0x20:
            out.append(pad + "tellTarget(%s);" % pop().s)
        elif op == 0x24:
            d = pop(); t = pop(); s = pop()
            out.append(pad + "duplicateMovieClip(%s, %s, %s);" % (s.s, t.s, d.s))
        elif op == 0x25:
            out.append(pad + "removeMovieClip(%s);" % pop().s)
        elif op == 0x27:
            t = pop(); lock = pop(); c = pop()
            if isinstance(c.lit, (int, float)) and c.lit:
                for _ in range(4):
                    pop()
            out.append(pad + "startDrag(%s);" % t.s)
        elif op == 0x28:
            out.append(pad + "stopDrag();")
        elif op == 0x94:
            o = pop()
            out.append(pad + "with (%s) { /* until %d */" % (o.s, a.args[0]))
        elif op == 0x8F:
            out.append(pad + "try { // %r" % (a.args,))
        elif op == 0x00:
            pass
        elif op == 0x9E:
            out.append(pad + "call(%s);" % pop().s)
        else:
            out.append(pad + "// unhandled %s %r" % (a.name, a.args))


def disasm(data, start, end, indent=""):
    lines = []
    for a in parse_actions(data, start, end, None):
        if a.op == 0x88:
            lines.append("%s%6d ConstantPool [%d]" % (indent, a.off, len(a.args[0])))
        elif a.op in (0x8E, 0x9B):
            lines.append("%s%6d %s %r" % (indent, a.off, a.name, a.args[:4]))
            lines.extend(disasm(data, a.args[4][0], a.args[4][1], indent + "    "))
        else:
            lines.append("%s%6d %s %r" % (indent, a.off, a.name, a.args))
    return lines
