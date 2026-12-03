"""Symbolic-execution deobfuscator + CFG structurer for control-flow-flattened AVM1.

The obfuscator (SWF 8 era) does:
  * real code hidden in junk tags (code 253) reached through out-of-tag jumps,
  * a dispatcher on a local state var named with control chars ('\x01'),
  * opaque predicates using constants pushed before jumping back to the dispatcher,
  * helper functions ('\x01\x02') returning constants.
We execute symbolically over the whole decompressed buffer: obfuscator variables and
literals are folded, real operations become statements/expressions, real conditional
branches split blocks. The resulting CFG is structured back into AS-like source.
"""
import struct, math
import avm1
from avm1 import E, PREC, par, quote, is_ident, binop, negate, PROPS, fmt_num

NOLIT = avm1  # sentinel: any object that is never a literal value


class Null:
    def __repr__(self):
        return "null"


class Undef:
    def __repr__(self):
        return "undefined"


NULL = Null()
UNDEF = Undef()


def is_obf(name):
    return isinstance(name, str) and name != "" and all(ord(c) < 0x20 for c in name)


def L(v):
    """literal value -> E"""
    if v is NULL:
        return E("null", "atom", NULL)
    if v is UNDEF:
        return E("undefined", "atom", UNDEF)
    if isinstance(v, bool):
        return E("true" if v else "false", "atom", v)
    if isinstance(v, (int, float)):
        s = fmt_num(float(v)) if isinstance(v, float) else str(v)
        return E(s, "unary" if s.startswith("-") else "atom", v)
    if isinstance(v, str):
        return E(quote(v), "atom", v)
    raise TypeError(v)


def islit(e):
    return e.lit is not None and e.lit is not NOLIT


def lit_kind(e):
    v = e.lit
    if v is NULL or v is UNDEF:
        return "nu"
    if isinstance(v, bool):
        return "bool"
    if isinstance(v, (int, float)):
        return "num"
    if isinstance(v, str):
        return "str"
    return None


def to_num(v):
    if v is NULL:
        return 0.0
    if v is UNDEF:
        return float("nan")
    if isinstance(v, bool):
        return 1.0 if v else 0.0
    if isinstance(v, (int, float)):
        return float(v)
    if isinstance(v, str):
        try:
            s = v.strip()
            if s.lower().startswith("0x"):
                return float(int(s, 16))
            return float(s) if s else 0.0
        except ValueError:
            return float("nan")
    return float("nan")


def to_bool(v):
    if v is NULL or v is UNDEF:
        return False
    if isinstance(v, bool):
        return v
    if isinstance(v, (int, float)):
        return not (v == 0 or v != v)
    if isinstance(v, str):
        return len(v) > 0  # SWF7+
    return True


def to_str(v):
    if v is NULL:
        return "null"
    if v is UNDEF:
        return ""  # SWF7+: "undefined"; rarely matters for folding
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return fmt_num(float(v))
    return v


def num(v):
    """normalize python float result"""
    if isinstance(v, float) and v == int(v) and abs(v) < 2 ** 53:
        return int(v)
    return v


def to_i32(v):
    f = to_num(v)
    if f != f or f in (float("inf"), float("-inf")):
        return 0
    n = int(f) & 0xFFFFFFFF
    return n - (1 << 32) if n & 0x80000000 else n


def cnt_of(n):
    if not islit(n):
        return 0
    f = to_num(n.lit)
    if f != f or f < 0 or f > 256:
        return 0
    return int(f)


def fold(op, args):
    """args are python literal values; returns literal or raise ValueError"""
    if op in (0x0A,):
        return num(to_num(args[0]) + to_num(args[1]))
    if op == 0x47:
        a, b = args
        if isinstance(a, str) or isinstance(b, str):
            return to_str(a) + to_str(b)
        return num(to_num(a) + to_num(b))
    if op == 0x0B:
        return num(to_num(args[0]) - to_num(args[1]))
    if op == 0x0C:
        return num(to_num(args[0]) * to_num(args[1]))
    if op == 0x0D:
        b = to_num(args[1])
        if b == 0:
            raise ValueError
        return num(to_num(args[0]) / b)
    if op == 0x3F:
        b = to_num(args[1])
        if b == 0:
            raise ValueError
        return num(math.fmod(to_num(args[0]), b))
    if op == 0x0E:
        return to_num(args[0]) == to_num(args[1])
    if op == 0x49:
        a, b = args
        if type(a) == type(b) or (isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool) and not isinstance(b, bool)):
            return a == b
        if (a is NULL or a is UNDEF) and (b is NULL or b is UNDEF):
            return True
        if a is NULL or a is UNDEF or b is NULL or b is UNDEF:
            return False
        return to_num(a) == to_num(b)
    if op == 0x66:
        a, b = args
        if isinstance(a, bool) != isinstance(b, bool):
            return False
        if type(a) != type(b) and not (isinstance(a, (int, float)) and isinstance(b, (int, float))):
            return False
        return a == b
    if op in (0x0F, 0x48):
        a, b = args
        if op == 0x48 and isinstance(a, str) and isinstance(b, str):
            return a < b
        return to_num(a) < to_num(b)
    if op == 0x67:
        a, b = args
        if isinstance(a, str) and isinstance(b, str):
            return a > b
        return to_num(a) > to_num(b)
    if op == 0x12:
        return not to_bool(args[0])
    if op == 0x10:
        return to_bool(args[0]) and to_bool(args[1])
    if op == 0x11:
        return to_bool(args[0]) or to_bool(args[1])
    if op == 0x60:
        return to_i32(args[0]) & to_i32(args[1])
    if op == 0x61:
        return to_i32(to_i32(args[0]) | to_i32(args[1]))
    if op == 0x62:
        return to_i32(to_i32(args[0]) ^ to_i32(args[1]))
    if op == 0x63:
        return to_i32(to_i32(args[0]) << (to_i32(args[1]) & 31))
    if op == 0x64:
        return to_i32(args[0]) >> (to_i32(args[1]) & 31)
    if op == 0x65:
        return (to_i32(args[0]) & 0xFFFFFFFF) >> (to_i32(args[1]) & 31)
    if op == 0x50:
        return num(to_num(args[0]) + 1)
    if op == 0x51:
        return num(to_num(args[0]) - 1)
    if op == 0x18:
        f = to_num(args[0])
        if f != f:
            return 0
        return int(f)
    if op == 0x4A:
        return num(to_num(args[0]))
    if op == 0x4B:
        return to_str(args[0])
    if op == 0x21:
        return to_str(args[0]) + to_str(args[1])
    if op == 0x13:
        return to_str(args[0]) == to_str(args[1])
    raise ValueError


ARITY = {0x0A: 2, 0x47: 2, 0x0B: 2, 0x0C: 2, 0x0D: 2, 0x3F: 2, 0x0E: 2, 0x49: 2, 0x66: 2,
         0x0F: 2, 0x48: 2, 0x67: 2, 0x12: 1, 0x10: 2, 0x11: 2, 0x60: 2, 0x61: 2, 0x62: 2,
         0x63: 2, 0x64: 2, 0x65: 2, 0x50: 1, 0x51: 1, 0x18: 1, 0x4A: 1, 0x4B: 1, 0x21: 2,
         0x13: 2}


_decode_cache = {}


def decode_one(data, pos):
    key = (id(data), pos)
    a = _decode_cache.get(key)
    if a is None:
        acts = avm1.parse_actions(data, pos, pos + 1, None)
        a = acts[0]
        _decode_cache[key] = a
    return a


class Block:
    __slots__ = ("id", "stmts", "term", "key", "steps", "label")

    def __init__(self, bid, key):
        self.id = bid
        self.key = key
        self.stmts = []
        self.term = None  # ('goto', b) | ('cond', E, bt, bf) | ('exit',)
        self.steps = []   # list of (statekey, stmt_index) for split support
        self.label = None


class Restart(Exception):
    pass


class TooBig(Exception):
    pass


class SymExec:
    MAX_STEPS = 400000

    def __init__(self, data, start, end, pool, regnames, globals_, depth=0):
        self.data = data
        self.start = start
        self.end = end
        self.pool0 = tuple(pool or ())
        self.regnames = dict(regnames or {})
        self.g = globals_          # shared: obf function constants, warnings
        self.depth = depth
        self.temps = {}            # (pc, env, pool, depth) -> {slot: tempname}
        self.tempn = [0]

    # ------------------------------------------------------------------
    def run(self):
        for _ in range(30):
            try:
                return self._run()
            except Restart:
                continue
        raise TooBig("restart limit")

    def _run(self):
        self.blocks = []
        self.visit = {}       # statekey -> (block, stmt_index, step_index)
        self.depthkey = {}    # (pc, env, poolid, depth) -> stack strings tuple
        self.steps = 0
        entry = self.new_block(None)
        work = [(entry, self.start, (), self.pool0, [])]
        while work:
            blk, pc, env, pool, stack = work.pop()
            self.exec_block(blk, pc, env, pool, stack, work)
        return self.blocks[0]

    def new_block(self, key):
        b = Block(len(self.blocks), key)
        self.blocks.append(b)
        return b

    def reg(self, r):
        return self.regnames.get(r, "r%d" % r)

    # ------------------------------------------------------------------
    def split(self, blk, sidx, stmt_i):
        """split blk at step index sidx; returns new block containing the tail"""
        nb = self.new_block(blk.steps[sidx][0])
        nb.stmts = blk.stmts[stmt_i:]
        nb.term = blk.term
        nb.steps = blk.steps[sidx:]
        blk.stmts = blk.stmts[:stmt_i]
        blk.term = ("goto", nb)
        blk.steps = blk.steps[:sidx]
        for k, (sk, si) in enumerate(nb.steps):
            self.visit[sk] = (nb, si - stmt_i, k)
            nb.steps[k] = (sk, si - stmt_i)
        return nb

    def goto_state(self, blk, pc, env, pool, stack, work):
        """end blk with a jump to the state; creates or reuses target block"""
        key = (pc, env, pool, tuple(e.s for e in stack))
        hit = self.visit.get(key)
        if hit is not None:
            tb, si, k = hit
            if k == 0:
                blk.term = ("goto", tb)
                return tb
            nb = self.split(tb, k, si)
            if blk is tb:
                blk = nb  # we were splitting ourselves (self-loop)
                # blk's term was moved to nb; the goto from original block was set by split
                return nb
            blk.term = ("goto", nb)
            return nb
        nb = self.new_block(key)
        blk.term = ("goto", nb)
        work.append((nb, pc, env, pool, list(stack)))
        return nb

    # ------------------------------------------------------------------
    def exec_block(self, blk, pc, env, pool, stack, work):
        out = blk.stmts
        envd = dict(env)
        while True:
            self.steps += 1
            if self.steps > self.MAX_STEPS:
                raise TooBig("step limit")
            if pc >= self.end or pc < 0 or pc >= len(self.data):
                blk.term = ("exit",)
                return
            envt = tuple(sorted(envd.items()))
            skey = (pc, envt, pool, tuple(e.s for e in stack))
            # merge detection on (pc, env, pool, depth) with differing stack contents
            dkey = (pc, envt, pool, len(stack))
            tslots = self.temps.get(dkey)
            if tslots:
                for slot, tname in tslots.items():
                    if stack[slot].s != tname:
                        out.append("%s = %s;" % (tname, stack[slot].s))
                        stack[slot] = E(tname)
                skey = (pc, envt, pool, tuple(e.s for e in stack))
            prev = self.depthkey.get(dkey)
            if prev is not None and prev != skey[3]:
                # different stack contents at same point -> introduce temps for differing slots
                cur = skey[3]
                slots = {}
                for i_, (x, y) in enumerate(zip(prev, cur)):
                    if x != y:
                        slots[i_] = "_t%d" % self.tempn[0]
                        self.tempn[0] += 1
                d = self.temps.setdefault(dkey, {})
                for s_, n_ in slots.items():
                    if s_ not in d:
                        d[s_] = n_
                raise Restart()
            self.depthkey[dkey] = skey[3]
            hit = self.visit.get(skey)
            if hit is not None:
                tb, si, k = hit
                if tb is blk:
                    # loop back into our own block: split ourselves
                    if k == 0:
                        blk.term = ("goto", blk)
                        return
                    nb = self.split(blk, k, si)
                    # after split, blk -> goto nb ; nb holds the tail incl. what we've appended
                    nb.term = ("goto", nb)
                    return
                if k == 0:
                    blk.term = ("goto", tb)
                else:
                    nb = self.split(tb, k, si)
                    blk.term = ("goto", nb)
                return
            self.visit[skey] = (blk, len(out), len(blk.steps))
            blk.steps.append((skey, len(out)))

            a = decode_one(self.data, pc)
            op = a.op
            npc = a.end
            if self.g.get("debug") and self.depth == self.g.get("debug_depth", 0):
                print("DBG", blk.id, pc, a.name, (a.args if a.op != 0x88 else len(a.args[0])), "|", [e.s[:30] for e in stack[-4:]], dict(envd))
            # ---------------- control flow
            if op == 0x99:  # Jump
                pc = a.args[0]
                continue
            if op == 0x9D:  # If
                if not stack:
                    out.append("// <If on empty stack at %d>" % pc)
                    blk.term = ("exit",)
                    return
                c = stack.pop()
                if islit(c):
                    pc = a.args[0] if to_bool(c.lit) else npc
                    continue
                # real branch
                envt2 = tuple(sorted(envd.items()))
                tb = self.new_block(None)
                fb = self.new_block(None)
                blk.term = ("cond", c, tb, fb)
                st_t = list(stack)
                if getattr(c, "enumexit", False) and st_t and getattr(st_t[-1], "enum", None) is not None:
                    st_t.pop()
                self.goto_state(tb, a.args[0], envt2, pool, st_t, work)
                self.goto_state(fb, npc, envt2, pool, list(stack), work)
                return
            if op == 0x00:
                blk.term = ("exit",)
                return
            if op == 0x3E:  # Return
                v = self.pop(stack)
                out.append("return;" if v.s == "undefined" else "return %s;" % v.s)
                blk.term = ("exit",)
                return
            if op == 0x2A:
                out.append("throw %s;" % self.pop(stack).s)
                blk.term = ("exit",)
                return
            # ---------------- state ops
            if op == 0x88:
                pool = tuple(a.args[0])
                pc = npc
                continue
            if op == 0x96:
                for (t, v) in a.args:
                    stack.append(self.pushval(pool, t, v))
                pc = npc
                continue
            if op in ARITY:
                n = ARITY[op]
                if len(stack) >= n and all(islit(x) for x in stack[-n:]):
                    vals = [x.lit for x in stack[-n:]]
                    try:
                        r = fold(op, vals)
                        del stack[-n:]
                        stack.append(L(r))
                        pc = npc
                        continue
                    except ValueError:
                        pass
            if op == 0x1C and stack and isinstance(stack[-1].lit, str) and is_obf(stack[-1].lit):  # GetVariable
                n = self.pop(stack)
                if True:
                    if n.lit in envd:
                        stack.append(L(envd[n.lit]))
                    else:
                        stack.append(L(UNDEF))
                    pc = npc
                    continue
            if op in (0x1D, 0x3C):  # SetVariable / DefineLocal
                if len(stack) >= 2 and isinstance(stack[-2].lit, str) and is_obf(stack[-2].lit):
                    v = stack.pop(); n = stack.pop()
                    if islit(v):
                        envd[n.lit] = v.lit
                    else:
                        out.append("// obf var %r = %s" % (n.lit, v.s))
                        envd.pop(n.lit, None)
                    pc = npc
                    continue
            if op == 0x41:
                if stack and isinstance(stack[-1].lit, str) and is_obf(stack[-1].lit):
                    stack.pop()
                    pc = npc
                    continue
            if op == 0x3D:  # CallFunction
                if len(stack) >= 2 and isinstance(stack[-1].lit, str) and is_obf(stack[-1].lit):
                    nm = stack[-1].lit
                    cnt = stack[-2].lit if islit(stack[-2]) else 0
                    if nm in self.g["obf_funcs"]:
                        stack.pop(); stack.pop()
                        for _ in range(int(to_num(cnt))):
                            self.pop(stack)
                        stack.append(L(self.g["obf_funcs"][nm]))
                        pc = npc
                        continue
            if op in (0x8E, 0x9B):
                name = a.args[0]
                if is_obf(name):
                    r = self.const_function(a, pool)
                    if r is not None:
                        self.g["obf_funcs"][name] = r
                        pc = npc
                        continue
                txt = self.func_text(a, pool)
                if name:
                    out.extend(txt)
                else:
                    stack.append(E("\n".join(txt), "atom"))
                pc = npc
                continue
            if op == 0x4C:  # dup
                if stack:
                    stack.append(stack[-1])
                pc = npc
                continue
            if op == 0x4D:
                if len(stack) >= 2:
                    stack[-1], stack[-2] = stack[-2], stack[-1]
                pc = npc
                continue
            if op == 0x17:  # Pop
                e = self.pop(stack)
                if not islit(e) and not getattr(e, "enum", None) and not e.s.startswith("<") and ("(" in e.s or "=" in e.s or "delete" in e.s):
                    out.append(e.s + ";")
                pc = npc
                continue
            if op == 0x87 and stack and getattr(stack[-1], "enum", None) is not None:
                rn = self.reg(a.args[0])
                m = stack[-1]
                out.append("%s = __nextkey(%s);" % (rn, m.enum.s))
                k = E(rn)
                k.enumkey = m
                stack.append(k)
                pc = npc
                continue
            if op == 0x87:  # StoreRegister
                r = a.args[0]
                rn = self.reg(r)
                if stack:
                    v = stack[-1]
                    if v.s != rn:
                        out.append("%s = %s;" % (rn, v.s))
                    stack[-1] = E(rn)
                pc = npc
                continue
            if op in (0x46, 0x55):
                o = self.pop(stack)
                m = E("<enum %s>" % o.s)
                m.enum = o
                stack.append(m)
                pc = npc
                continue
            if op == 0x94:
                o = self.pop(stack)
                out.append("with (%s) { // ends at %d (flattened)" % (o.s, a.args[0]))
                pc = npc
                continue
            if op == 0x8F:
                out.append("try { // %r" % (a.args,))
                pc = npc
                continue
            # generic statement/expression op via the plain decompiler
            try:
                self.simple(a, pool, stack, out)
            except IndexError:
                out.append("// <stack underflow at %d %s>" % (pc, a.name))
            pc = npc

    def pop(self, stack):
        if not stack:
            return E("<underflow>")
        top = stack[-1]
        m = getattr(top, "enum", None)
        if m is not None:
            k = E("<key in %s>" % m.s)
            k.enumkey = top
            return k
        return stack.pop()

    def pushval(self, pool, t, v):
        if t == "str":
            return L(v)
        if t == "num":
            if isinstance(v, float) and v == int(v) and abs(v) < 2 ** 53:
                return L(int(v)) if not (v == 0 and math.copysign(1, v) < 0) else L(v)
            return L(v)
        if t == "null":
            return L(NULL)
        if t == "undef":
            return L(UNDEF)
        if t == "reg":
            return E(self.reg(v))
        if t == "bool":
            return L(v)
        if t == "const":
            if v < len(pool):
                return L(pool[v])
            return E("<const%d>" % v)
        return E("<bad>")

    # ------------------------------------------------------------------
    def const_function(self, a, pool):
        name, params, regc, flags, (bs, be) = a.args
        sub = SymExec(self.data, bs, be, pool, {}, self.g, self.depth + 1)
        try:
            entry = sub.run()
        except (TooBig, RecursionError):
            return None
        if len(sub.blocks) == 1 and len(entry.stmts) == 1 and entry.stmts[0].startswith("return "):
            s = entry.stmts[0][7:-1]
            try:
                return int(s)
            except ValueError:
                try:
                    return float(s)
                except ValueError:
                    return None
        return None

    def func_regnames(self, a):
        name, params, regc, flags, _ = a.args
        regnames = {}
        if a.op == 0x8E:
            r = 1
            lo = flags & 0xFF
            hi = (flags >> 8) & 0xFF
            # byte0 (MSB..LSB): PreloadParent PreloadRoot SuppressSuper PreloadSuper
            #                   SuppressArguments PreloadArguments SuppressThis PreloadThis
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
            regnames = dict(self.regnames)
        return regnames

    def func_text(self, a, pool):
        name, params, regc, flags, (bs, be) = a.args
        regnames = self.func_regnames(a)
        sub = SymExec(self.data, bs, be, pool, regnames, self.g, self.depth + 1)
        pnames = [pn for (_, pn) in params]
        head = ("function %s(%s)" % (name, ", ".join(pnames))) if name else "function(%s)" % ", ".join(pnames)
        try:
            entry = sub.run()
            body = Structurer(sub.blocks, entry).emit()
        except (TooBig, RecursionError) as ex:
            body = ["// FAILED to deobfuscate function body: %r" % ex]
        return [head + " {"] + ["    " + l for l in body] + ["}"]

    # ------------------------------------------------------------------
    def simple(self, a, pool, stack, out):
        """Expression/statement building for non-control ops (mirrors avm1.Decompiler.simple)"""
        op = a.op
        pop = lambda: self.pop(stack)
        push = stack.append
        member = self.member
        if op == 0x1C:
            n = pop()
            nm = n.lit if isinstance(n.lit, str) else None
            push(E(nm) if nm is not None and is_ident(nm) else E("eval(%s)" % n.s, "call"))
        elif op == 0x1D:
            v = pop(); n = pop()
            nm = n.lit if isinstance(n.lit, str) else None
            lhs = nm if nm and is_ident(nm) else "set(%s)" % n.s
            out.append("%s = %s;" % (lhs, v.s))
        elif op == 0x3C:
            v = pop(); n = pop()
            out.append("var %s = %s;" % (n.lit if isinstance(n.lit, str) else n.s, v.s))
        elif op == 0x41:
            n = pop()
            out.append("var %s;" % (n.lit if isinstance(n.lit, str) else n.s))
        elif op == 0x4E:
            p = pop(); o = pop()
            push(member(o, p))
        elif op == 0x4F:
            v = pop(); p = pop(); o = pop()
            out.append("%s = %s;" % (member(o, p).s, v.s))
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
            b = pop(); x = pop()
            r = binop(x, b, "==", "eq")
            if getattr(x, "enumkey", None) is not None and b.lit is NULL:
                r.enumexit = True
            push(r)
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
            b = pop(); x = pop(); push(binop(x, b, "&&", "land"))
        elif op == 0x11:
            b = pop(); x = pop(); push(binop(x, b, "||", "lor"))
        elif op == 0x12:
            x = pop()
            r = negate(x)
            if getattr(x, "enumexit", False):
                r.enumexit = False
            push(r)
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
            out.append("setProperty(%s, %s, %s);" % (tgt.s, pn, v.s))
        elif op == 0x3D:
            nm = pop(); n = pop()
            cnt = cnt_of(n)
            args = [pop().s for _ in range(cnt)]
            fn = nm.lit if isinstance(nm.lit, str) else None
            fs = fn if fn and is_ident(fn) else "eval(%s)" % nm.s
            push(E("%s(%s)" % (fs, ", ".join(args)), "call"))
        elif op == 0x52:
            mn = pop(); o = pop(); n = pop()
            cnt = cnt_of(n)
            args = [pop().s for _ in range(cnt)]
            if mn.lit is UNDEF or (isinstance(mn.lit, str) and mn.lit == ""):
                push(E("%s(%s)" % (par(o, "call"), ", ".join(args)), "call"))
            else:
                push(E("%s(%s)" % (member(o, mn).s, ", ".join(args)), "call"))
        elif op == 0x40:
            nm = pop(); n = pop()
            cnt = cnt_of(n)
            args = [pop().s for _ in range(cnt)]
            fs = nm.lit if isinstance(nm.lit, str) else nm.s
            push(E("new %s(%s)" % (fs, ", ".join(args)), "new"))
        elif op == 0x53:
            mn = pop(); o = pop(); n = pop()
            cnt = cnt_of(n)
            args = [pop().s for _ in range(cnt)]
            if mn.lit is UNDEF or (isinstance(mn.lit, str) and mn.lit == ""):
                push(E("new %s(%s)" % (par(o, "call"), ", ".join(args)), "new"))
            else:
                push(E("new %s(%s)" % (member(o, mn).s, ", ".join(args)), "new"))
        elif op == 0x42:
            n = pop()
            cnt = cnt_of(n)
            push(E("[%s]" % ", ".join(pop().s for _ in range(cnt))))
        elif op == 0x43:
            n = pop()
            cnt = cnt_of(n)
            items = []
            for _ in range(cnt):
                v = pop(); k_ = pop()
                items.append("%s: %s" % (k_.lit if isinstance(k_.lit, str) else k_.s, v.s))
            push(E("{%s}" % ", ".join(reversed(items))))
        elif op == 0x3A:
            p = pop(); o = pop(); push(E("delete %s" % member(o, p).s, "unary"))
        elif op == 0x3B:
            n = pop(); push(E("delete %s" % (n.lit if isinstance(n.lit, str) else n.s), "unary"))
        elif op == 0x26:
            out.append("trace(%s);" % pop().s)
        elif op == 0x69:
            sup = pop(); sub = pop()
            out.append("%s extends %s;" % (sub.s, sup.s))
        elif op == 0x2C:
            c = pop(); n = pop()
            cnt = cnt_of(n)
            ifs = [pop().s for _ in range(cnt)]
            out.append("%s implements %s;" % (c.s, ", ".join(ifs)))
        elif op == 0x45:
            push(E("targetPath(%s)" % pop().s, "call"))
        elif op == 0x07:
            out.append("stop();")
        elif op == 0x06:
            out.append("play();")
        elif op == 0x04:
            out.append("nextFrame();")
        elif op == 0x05:
            out.append("prevFrame();")
        elif op == 0x09:
            out.append("stopAllSounds();")
        elif op == 0x81:
            out.append("gotoAndStop(%d);" % (a.args[0] + 1))
        elif op == 0x8C:
            out.append("gotoAndStop(%s);" % quote(a.args[0]))
        elif op == 0x9F:
            out.append("%s(%s);" % ("gotoAndPlay" if a.args[0] else "gotoAndStop", pop().s))
        elif op == 0x83:
            out.append("getURL(%s, %s);" % (quote(a.args[0]), quote(a.args[1])))
        elif op == 0x9A:
            t = pop(); u = pop()
            out.append("getURL(%s, %s); // flags %d" % (u.s, t.s, a.args[0]))
        elif op == 0x8B:
            out.append("tellTarget(%s);" % quote(a.args[0]))
        elif op == 0x20:
            out.append("tellTarget(%s);" % pop().s)
        elif op == 0x24:
            d = pop(); t = pop(); s = pop()
            out.append("duplicateMovieClip(%s, %s, %s);" % (s.s, t.s, d.s))
        elif op == 0x25:
            out.append("removeMovieClip(%s);" % pop().s)
        elif op == 0x27:
            t = pop(); lock = pop(); c = pop()
            if islit(c) and to_bool(c.lit):
                for _ in range(4):
                    pop()
            out.append("startDrag(%s);" % t.s)
        elif op == 0x28:
            out.append("stopDrag();")
        elif op == 0x9E:
            out.append("call(%s);" % pop().s)
        elif op == 0x08:
            out.append("toggleHighQuality();")
        else:
            out.append("// unhandled %s %r" % (a.name, a.args))

    def member(self, obj, prop):
        n = prop.lit if isinstance(prop.lit, str) else None
        if n is not None and is_ident(n):
            return E("%s.%s" % (par(obj, "member"), n), "member")
        return E("%s[%s]" % (par(obj, "member"), prop.s), "member")


# ======================================================================
class Structurer:
    def __init__(self, blocks, entry):
        self.entry = entry
        self.compact(blocks)

    def compact(self, blocks):
        # follow trivial goto chains (empty blocks), compute reachable set
        def resolve(b, seen=None):
            seen = seen or set()
            while b.term and b.term[0] == "goto" and not b.stmts and b.id not in seen:
                seen.add(b.id)
                nxt = b.term[1]
                if nxt is b:
                    break
                b = nxt
            return b

        self.entry = resolve(self.entry)
        order = []
        seen = set()
        stack = [self.entry]
        while stack:
            b = stack.pop()
            if b.id in seen:
                continue
            seen.add(b.id)
            order.append(b)
            t = b.term or ("exit",)
            if t[0] == "goto":
                nb = resolve(t[1])
                b.term = ("goto", nb)
                stack.append(nb)
            elif t[0] == "cond":
                bt, bf = resolve(t[2]), resolve(t[3])
                if bt is bf:
                    b.stmts.append("%s;" % t[1].s if False else "// (both branches same)")
                    b.term = ("goto", bt)
                    stack.append(bt)
                else:
                    b.term = ("cond", t[1], bt, bf)
                    stack.append(bf)
                    stack.append(bt)
            else:
                b.term = ("exit",)
        # merge linear chains: b -> goto c where c has single predecessor
        preds = {b.id: [] for b in order}
        for b in order:
            for s in self.succs(b):
                preds[s.id].append(b)
        changed = True
        byid = {b.id: b for b in order}
        while changed:
            changed = False
            for b in list(byid.values()):
                if b.id not in byid:
                    continue
                if b.term[0] == "goto":
                    c = b.term[1]
                    if c is not b and c is not self.entry and len(preds.get(c.id, [])) == 1 and c.id in byid:
                        b.stmts.extend(c.stmts)
                        b.term = c.term
                        for s in self.succs(c):
                            preds[s.id] = [b if p is c else p for p in preds[s.id]]
                        del byid[c.id]
                        changed = True
        self.blocks = [b for b in order if b.id in byid]
        self.preds = {b.id: preds[b.id] for b in self.blocks}

    @staticmethod
    def succs(b):
        t = b.term
        if t[0] == "goto":
            return [t[1]]
        if t[0] == "cond":
            return [t[2], t[3]]
        return []

    # --- dominance analysis
    def analyze(self):
        blocks = self.blocks
        # RPO
        post = []
        seen = set()

        def dfs(b):
            st = [(b, iter(self.succs(b)))]
            seen.add(b.id)
            while st:
                n, it = st[-1]
                nxt = next(it, None)
                if nxt is None:
                    post.append(n)
                    st.pop()
                elif nxt.id not in seen:
                    seen.add(nxt.id)
                    st.append((nxt, iter(self.succs(nxt))))
        dfs(self.entry)
        rpo = list(reversed(post))
        self.rpo = rpo
        self.rpoi = {b.id: i for i, b in enumerate(rpo)}
        self.idom = self.dominators(rpo, lambda b: [p for p in self.preds[b.id] if p.id in self.rpoi], self.entry)
        # loops: back edges
        self.loops = {}  # header id -> set of node ids
        for b in rpo:
            for s in self.succs(b):
                if self.dominates(s, b):
                    body = self.loops.setdefault(s.id, {s.id})
                    # natural loop
                    st = [b]
                    while st:
                        x = st.pop()
                        if x.id not in body:
                            body.add(x.id)
                            st.extend(p for p in self.preds[x.id] if p.id in self.rpoi)
        # post dominators with virtual exit
        EXIT = Block(-1, None)
        EXIT.term = ("exit",)
        exits = [b for b in rpo if not self.succs(b)]
        rsucc = {b.id: [] for b in rpo}
        rsucc[-1] = []
        for b in rpo:
            ss = self.succs(b)
            if not ss:
                rsucc[-1].append(b)
            for s in ss:
                rsucc[s.id].append(b)
        # reverse graph: preds in reverse graph = succs in forward graph
        # need an order: reverse postorder of reverse graph from EXIT
        post2 = []
        seen2 = set()
        byid = {b.id: b for b in rpo}
        byid[-1] = EXIT

        st = [(EXIT, iter(rsucc[-1]))]
        seen2.add(-1)
        while st:
            n, it = st[-1]
            nxt = next(it, None)
            if nxt is None:
                post2.append(n)
                st.pop()
            elif nxt.id not in seen2:
                seen2.add(nxt.id)
                st.append((nxt, iter(rsucc[nxt.id])))
        rpo2 = list(reversed(post2))

        def rpreds(b):
            if b.id == -1:
                return []
            ss = self.succs(b)
            return [byid[-1]] if not ss else [s for s in ss if s.id in seen2]
        self.ipdom = self.dominators(rpo2, rpreds, EXIT)
        self.EXIT = EXIT

    def dominators(self, order, preds, entry):
        idx = {b.id: i for i, b in enumerate(order)}
        idom = {entry.id: entry}

        def intersect(a, b):
            while a.id != b.id:
                while idx[a.id] > idx[b.id]:
                    a = idom[a.id]
                while idx[b.id] > idx[a.id]:
                    b = idom[b.id]
            return a
        changed = True
        while changed:
            changed = False
            for b in order:
                if b is entry:
                    continue
                ps = [p for p in preds(b) if p.id in idom and p.id in idx]
                if not ps:
                    continue
                new = ps[0]
                for p in ps[1:]:
                    new = intersect(p, new)
                if idom.get(b.id) is not new:
                    idom[b.id] = new
                    changed = True
        return idom

    def dominates(self, a, b):
        # does a dominate b
        x = b
        while True:
            if x.id == a.id:
                return True
            p = self.idom.get(x.id)
            if p is None or p is x:
                return False
            x = p

    # --- emission
    def emit(self):
        self.analyze()
        self.done = set()
        self.labels = set()
        out = []
        self.emit_seq(self.entry, None, [], out, 0)
        # insert labels
        res = []
        for l in out:
            res.append(l)
        if self.labels:
            res2 = []
            for l in res:
                if l.startswith("\x00LABEL"):
                    bid = int(l.split()[1])
                    if bid in self.labels:
                        res2.append("L%d:" % bid)
                else:
                    res2.append(l)
            return res2
        return [l for l in res if not l.startswith("\x00LABEL")]

    def loop_follow(self, h):
        body = self.loops[h.id]
        exits = []
        for bid in body:
            b = self.byid(bid)
            for s in self.succs(b):
                if s.id not in body and s not in exits:
                    exits.append(s)
        if not exits:
            return None
        ip = self.ipdom.get(h.id)
        for e in exits:
            if ip is not None and e.id == ip.id:
                return e
        exits.sort(key=lambda b: self.rpoi.get(b.id, 1 << 30))
        return exits[0]

    def byid(self, bid):
        if not hasattr(self, "_byid"):
            self._byid = {b.id: b for b in self.blocks}
        return self._byid[bid]

    def emit_seq(self, b, stop, loops, out, ind):
        """loops: list of (header, follow, body) innermost last"""
        pad = "    " * ind
        while b is not None and b is not stop and b.id != -1:
            # loop jumps
            for (h, f, body) in reversed(loops):
                if b is h:
                    out.append(pad + "continue;")
                    return
                if f is not None and b is f:
                    out.append(pad + "break;")
                    return
                break
            if b.id in self.done:
                self.labels.add(b.id)
                out.append(pad + "goto L%d;" % b.id)
                return
            if b.id in self.loops and not any(h is b for (h, _, _) in loops):
                f = self.loop_follow(b)
                body = self.loops[b.id]
                # while (cond) form: header has no stmts and cond exits loop
                t = b.term
                if not b.stmts and t[0] == "cond" and (t[2].id not in body or t[3].id not in body):
                    self.done.add(b.id)
                    out.append("\x00LABEL %d" % b.id)
                    if t[3].id not in body:
                        cond, inside, outside = t[1], t[2], t[3]
                    else:
                        cond, inside, outside = negate(t[1]), t[3], t[2]
                    if f is None or outside is not f:
                        f = outside
                    out.append(pad + "while (%s) {" % cond.s)
                    self.emit_seq(inside, b, loops + [(b, f, body)], out, ind + 1)
                    self.strip_trailing_continue(out, pad + "    ")
                    out.append(pad + "}")
                    b = f
                    continue
                out.append("\x00LABEL %d" % b.id)
                out.append(pad + "while (true) {")
                self.emit_block(b, stop=b, loops=loops + [(b, f, body)], out=out, ind=ind + 1, in_header=True)
                self.strip_trailing_continue(out, pad + "    ")
                out.append(pad + "}")
                b = f
                continue
            nb = self.emit_block(b, stop, loops, out, ind)
            if nb is None:
                return
            b = nb

    def strip_trailing_continue(self, out, pad):
        if out and out[-1] == pad + "continue;":
            out.pop()

    def emit_block(self, b, stop, loops, out, ind, in_header=False):
        """emit b's statements + terminator; returns the next block to continue with (or None)"""
        pad = "    " * ind
        self.done.add(b.id)
        out.append("\x00LABEL %d" % b.id)
        for s in b.stmts:
            for line in s.split("\n"):
                out.append(pad + line)
        t = b.term
        if in_header:
            # inside while(true): continue structurally within loop
            nxt = self.emit_term(b, t, loops, out, ind)
            if nxt is not None:
                self.emit_seq(nxt, stop if stop is not b else b, loops, out, ind)
            return None
        return self.emit_term(b, t, loops, out, ind)

    def jump_kw(self, target, loops):
        if loops:
            h, f, body = loops[-1]
            if target is h:
                return "continue;"
            if f is not None and target is f:
                return "break;"
        return None

    def emit_term(self, b, t, loops, out, ind):
        pad = "    " * ind
        if t[0] == "exit":
            return None
        if t[0] == "goto":
            return t[1]
        cond, bt, bf = t[1], t[2], t[3]
        kt, kf = self.jump_kw(bt, loops), self.jump_kw(bf, loops)
        if kt and kf:
            out.append(pad + "if (%s) {" % cond.s)
            out.append(pad + "    " + kt)
            out.append(pad + "}")
            out.append(pad + kf)
            return None
        if kt:
            out.append(pad + "if (%s) {" % cond.s)
            out.append(pad + "    " + kt)
            out.append(pad + "}")
            return bf
        if kf:
            out.append(pad + "if (%s) {" % negate(cond).s)
            out.append(pad + "    " + kf)
            out.append(pad + "}")
            return bt
        follow = self.ipdom.get(b.id)
        if follow is not None and follow.id == -1:
            follow = None
        # if follow lies outside current loop, don't use it as stop
        if loops and follow is not None and follow.id not in loops[-1][2]:
            follow = None
        if follow is bf:
            out.append(pad + "if (%s) {" % cond.s)
            self.emit_seq(bt, follow, loops, out, ind + 1)
            out.append(pad + "}")
            return follow
        if follow is bt:
            out.append(pad + "if (%s) {" % negate(cond).s)
            self.emit_seq(bf, follow, loops, out, ind + 1)
            out.append(pad + "}")
            return follow
        out.append(pad + "if (%s) {" % cond.s)
        self.emit_seq(bt, follow, loops, out, ind + 1)
        tmp = []
        self.emit_seq(bf, follow, loops, tmp, ind + 1)
        real = [l for l in tmp if not l.startswith("\x00")]
        if real:
            # else-if chain
            if real[0].startswith(pad + "    if (") and self.single_stmt(real, pad + "    "):
                out.append(pad + "} else " + real[0][len(pad) + 4:])
                first = True
                for l in tmp:
                    if l.startswith("\x00"):
                        out.append(l)
                        continue
                    if first:
                        first = False
                        continue
                    out.append(l[4:])
            else:
                out.append(pad + "} else {")
                out.extend(tmp)
                out.append(pad + "}")
        else:
            out.extend(tmp)
            out.append(pad + "}")
        return follow

    @staticmethod
    def single_stmt(lines, pad):
        depth = 0
        for n, l in enumerate(lines):
            if not l.startswith(pad):
                return False
            rest = l[len(pad):]
            if n > 0 and depth == 0 and not rest.startswith(" ") and not rest.startswith("}"):
                return False
            depth += l.count("{") - l.count("}")
        return True


def deobfuscate(data, start, end, pool=None, debug=False):
    g = {"obf_funcs": {}, "debug": debug}
    ex = SymExec(data, start, end, pool or (), {}, g)
    entry = ex.run()
    return Structurer(ex.blocks, entry).emit()
