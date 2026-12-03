#!/usr/bin/env python3
"""Generate the remake's original maps (crates/sim/maps/*.map) from feature descriptions.

Legend: '#' wall (h2), '%' crates (h1), 'O' column (h3), '.' floor, '1' player start,
'p' player respawn, 'Z' zombie spawn (border gap), 'D' fiend spawn (border gap),
'B' barrel, 'W' destructible wall, '+' pickup.
Run: python3 tools/mapgen.py
"""
import os, sys
from collections import deque

OUT = os.path.join(os.path.dirname(__file__), "..", "crates", "sim", "maps")


class M:
    def __init__(self, name, w, h):
        self.name, self.w, self.h = name, w, h
        self.g = [["." for _ in range(w)] for _ in range(h)]
        for x in range(w):
            self.g[0][x] = self.g[h - 1][x] = "#"
        for y in range(h):
            self.g[y][0] = self.g[y][w - 1] = "#"

    def rect(self, x0, y0, x1, y1, ch="#"):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                self.g[y][x] = ch
        return self

    def pts(self, ch, *ps):
        for (x, y) in ps:
            self.g[y][x] = ch
        return self

    def mirror4(self, ch, *ps):
        """place symmetric copies (x,y), (w-1-x,y), (x,h-1-y), (w-1-x,h-1-y)"""
        for (x, y) in ps:
            for (a, b) in {(x, y), (self.w - 1 - x, y), (x, self.h - 1 - y), (self.w - 1 - x, self.h - 1 - y)}:
                self.g[b][a] = ch
        return self

    def mrect(self, x0, y0, x1, y1, ch="#"):
        for (a0, a1) in {(x0, x1), (self.w - 1 - x1, self.w - 1 - x0)}:
            for (b0, b1) in {(y0, y1), (self.h - 1 - y1, self.h - 1 - y0)}:
                self.rect(a0, b0, a1, b1, ch)
        return self

    def gaps(self, ch, side, *idx):
        for i in idx:
            if side == "top":
                self.g[0][i] = ch
            elif side == "bottom":
                self.g[self.h - 1][i] = ch
            elif side == "left":
                self.g[i][0] = ch
            else:
                self.g[i][self.w - 1] = ch
        return self

    def validate(self):
        g, w, h = self.g, self.w, self.h
        solid = lambda x, y: g[y][x] in "#%O" or x in (0, w - 1) or y in (0, h - 1)
        start = [(x, y) for y in range(h) for x in range(w) if g[y][x] == "1"]
        assert len(start) == 1, self.name
        seen = {start[0]}
        q = deque(seen)
        while q:
            x, y = q.popleft()
            for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                nx, ny = x + dx, y + dy
                if 0 <= nx < w and 0 <= ny < h and (nx, ny) not in seen and not solid(nx, ny):
                    seen.add((nx, ny))
                    q.append((nx, ny))
        for y in range(h):
            for x in range(w):
                c = g[y][x]
                if c in "ZD":
                    assert x in (0, w - 1) or y in (0, h - 1), (self.name, "spawn not on border", x, y)
                    exits = [(x + dx, y + dy) for dx, dy in ((1, 0), (0, 1), (-1, 0), (0, -1))
                             if 0 <= x + dx < w and 0 <= y + dy < h and (x + dx, y + dy) in seen]
                    assert exits, (self.name, "spawn without reachable exit", x, y)
                elif c in ".1pBW+" and (x, y) not in seen:
                    raise AssertionError((self.name, "unreachable floor", x, y))
        return self

    def write(self, fname):
        self.validate()
        with open(os.path.join(OUT, fname), "w") as f:
            f.write('name = "%s"\n---\n' % self.name)
            for row in self.g:
                f.write("".join(row) + "\n")
        print("wrote", fname, self.w, "x", self.h)


def bunker():
    m = M("Bunker", 24, 17)
    m.mrect(5, 4, 6, 5, "O")
    m.gaps("Z", "top", 6, 7, 16, 17).gaps("Z", "bottom", 6, 7, 16, 17)
    m.gaps("Z", "left", 8).gaps("Z", "right", 8).gaps("D", "left", 4).gaps("D", "right", 12)
    m.mirror4("B", (3, 3), (10, 7))
    m.mirror4("p", (3, 7), (8, 2))
    m.pts("+", (11, 4), (12, 12))
    m.pts("1", (11, 8))
    return m


def crossroads():
    m = M("Crossroads", 30, 22)
    # plus-shaped partitions with doorways
    m.rect(14, 1, 15, 7).rect(14, 14, 15, 20).rect(1, 10, 9, 11).rect(20, 10, 28, 11)
    m.rect(14, 4, 15, 4, ".").rect(14, 17, 15, 17, ".").rect(5, 10, 5, 11, ".").rect(24, 10, 24, 11, ".")
    m.pts("W", (14, 4), (15, 4), (14, 17), (15, 17), (5, 10), (5, 11), (24, 10), (24, 11))
    m.mrect(6, 4, 7, 5, "%")
    m.gaps("Z", "top", 4, 5, 24, 25).gaps("Z", "bottom", 4, 5, 24, 25)
    m.gaps("Z", "left", 5, 16).gaps("Z", "right", 5, 16)
    m.gaps("D", "top", 10).gaps("D", "bottom", 19)
    m.mirror4("B", (11, 8), (3, 3))
    m.mirror4("p", (10, 3), (3, 8), (18, 8))
    m.mirror4("+", (7, 7))
    m.pts("1", (12, 12))
    return m


def foundry():
    m = M("Foundry", 40, 28)
    # furnace blocks
    m.mrect(8, 6, 11, 8, "#").mrect(17, 4, 18, 9, "O")
    # crate stacks
    m.mrect(4, 12, 5, 12, "%").mrect(13, 13, 15, 13, "%")
    # conveyor walls with gaps
    m.rect(23, 12, 30, 12, "%").rect(9, 15, 16, 15, "%")
    m.gaps("Z", "top", 3, 4, 13, 26, 35, 36).gaps("Z", "bottom", 3, 4, 13, 26, 35, 36)
    m.gaps("Z", "left", 6, 21).gaps("Z", "right", 6, 21)
    m.gaps("D", "left", 13).gaps("D", "right", 14).gaps("D", "top", 20)
    m.mirror4("B", (6, 4), (14, 6), (3, 9), (11, 11))
    m.mirror4("W", (20, 12))
    m.mirror4("p", (5, 5), (14, 3), (5, 10), (13, 10))
    m.mirror4("+", (9, 3))
    m.pts("1", (19, 13))
    return m


def long_hall():
    m = M("Long Hall", 52, 17)
    for x in range(6, 47, 8):
        m.rect(x, 4, x + 1, 5, "O").rect(x, 11, x + 1, 12, "O")
    for x in range(10, 43, 16):
        m.rect(x, 8, x + 1, 8, "%")
    m.gaps("Z", "left", 6, 7, 9, 10).gaps("Z", "right", 6, 7, 9, 10)
    m.gaps("Z", "top", 20, 31).gaps("Z", "bottom", 20, 31)
    m.gaps("D", "top", 3, 48).gaps("D", "bottom", 3, 48)
    m.mirror4("B", (4, 2), (18, 7), (24, 3))
    m.mirror4("p", (8, 2), (16, 6), (22, 2))
    m.mirror4("+", (12, 2))
    m.pts("W", (25, 6), (26, 6), (25, 10), (26, 10))
    m.pts("1", (25, 8))
    return m


def courtyard():
    m = M("Courtyard", 36, 36)
    m.rect(16, 16, 19, 19, "O")  # fountain
    # low garden walls with gaps around the centre
    m.rect(10, 10, 15, 10, "%").rect(20, 10, 25, 10, "%").rect(10, 25, 15, 25, "%").rect(20, 25, 25, 25, "%")
    m.rect(10, 11, 10, 15, "%").rect(10, 20, 10, 24, "%").rect(25, 11, 25, 15, "%").rect(25, 20, 25, 24, "%")
    m.mrect(4, 4, 5, 5, "#")
    m.gaps("Z", "top", 8, 9, 17, 18, 26, 27).gaps("Z", "bottom", 8, 9, 17, 18, 26, 27)
    m.gaps("Z", "left", 8, 17, 18, 27).gaps("Z", "right", 8, 17, 18, 27)
    m.gaps("D", "top", 3).gaps("D", "bottom", 32).gaps("D", "left", 32).gaps("D", "right", 3)
    m.mirror4("B", (13, 13), (7, 9), (15, 3))
    m.mirror4("p", (12, 12), (7, 7), (17, 5))
    m.mirror4("+", (3, 3), (14, 14))
    m.mirror4("W", (17, 10))
    m.pts("1", (17, 22))
    return m


def labyrinth():
    m = M("Labyrinth", 48, 40)
    # grid of wall segments forming corridors
    for y in range(6, 34, 7):
        for x in range(4, 44, 10):
            m.rect(x, y, x + 5, y, "#")
    for x in range(9, 40, 10):
        for y in range(9, 31, 7):
            m.rect(x, y, x, y + 3, "#")
    # destructible shortcuts
    for (x, y) in ((6, 6), (16, 13), (26, 20), (36, 27), (41, 6), (21, 27), (11, 20), (31, 13)):
        m.pts("W", (x, y))
    m.gaps("Z", "top", 2, 13, 23, 24, 35, 45).gaps("Z", "bottom", 2, 13, 23, 24, 35, 45)
    m.gaps("Z", "left", 3, 16, 23, 36).gaps("Z", "right", 3, 16, 23, 36)
    m.gaps("D", "top", 8, 40).gaps("D", "bottom", 8, 40).gaps("D", "left", 10, 30).gaps("D", "right", 10, 30)
    m.mirror4("B", (3, 9), (20, 3), (14, 16), (6, 17))
    m.mirror4("p", (5, 3), (14, 9), (4, 12), (19, 15))
    m.mirror4("+", (2, 2), (21, 10))
    m.pts("1", (24, 17))
    return m


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    for i, f in enumerate([bunker, crossroads, foundry, long_hall, courtyard, labyrinth], 1):
        m = f()
        m.write("%02d_%s.map" % (i, m.name.lower().replace(" ", "_")))
