# swfdecomp — SWF/AVM1 deobfuscating decompiler (stdlib-only Python)

Built for `assets/original/boxhead.swf` (Flash 8, AS2), whose bytecode is protected by
an obfuscator that (a) hides real code in junk tags (code 253) reached via out-of-tag
jumps, (b) control-flow-flattens every block through a dispatcher keyed on a local
named `"\x01"`, (c) inserts opaque predicates that consume constants pushed before
jumping back to the dispatcher, and (d) defines helper functions (`"\x01\x02"`) that
return constants.

`deobf.py` symbolically executes each action block over the *whole* decompressed SWF
buffer, folds obfuscator variables/literals, rebuilds a CFG of the real operations
(real branches = non-constant `If`), and structures it back into AS2-like source.

Regenerate:

    python3 -I tools/swfdecomp/dump.py tools/swfdecomp assets/original/boxhead.swf decompiled
    python3 -I tools/swfdecomp/maps.py tools/swfdecomp assets/original/boxhead.swf decompiled

Output conventions: `Thing.X` = `_global.Thing.X`; `rN` = registers/locals;
`_tN` = merge temps for `&&`/`||`/`?:`; `rN = __nextkey(o)` loops = `for (k in o)`.
