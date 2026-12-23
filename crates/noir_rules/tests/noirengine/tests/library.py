"""Plays the rules in a library that `noira build --library` made: library.py LIBRARY FRAMES [REPLAY]

This is the smallest engine that can do it. It keeps everything that the things have, gives it to the library before each
event and takes it back after it, as `compiler/inside.na` says. It prints the same hash after every frame as
`noira run --hashes`. It knows nothing about scenes, so the rules have to make all things themselves.
"""

import ctypes
import mmap
import struct
import sys

WORD = (1 << 64) - 1
ONE = {"number": "f", "whole": "f", "int": "i", "bool": "B", "color": "q", "text": "q", "exact": "q"}


def text_at(address):
    size = ctypes.c_int64.from_address(address).value
    return ctypes.string_at(address + 8, size)


def check_for_android(path):
    """Android's loader wants more of a library than Linux does: headers in memory, two parts with names, and a name."""
    with open(path, "rb") as file:
        data = file.read()
    if data[:4] != b"\x7fELF":
        return
    heads, parts, _, _, head, heads_count, part, parts_count, titles = struct.unpack_from("<QQIHHHHHH", data, 32)
    assert head == 56 and part == 64 and 0 < titles < parts_count, "the headers"
    heads = [struct.unpack_from("<IIQQQQQQ", data, heads + i * head) for i in range(heads_count)]
    parts = [struct.unpack_from("<IIQQQQIIQQ", data, parts + i * part) for i in range(parts_count)]
    loaded = [h for h in heads if h[0] == 1]
    assert loaded[0][2] == 0 and loaded[0][5] >= 64 + heads_count * head, "the headers are in memory"
    assert all(h[1] & 3 != 3 and h[2] + h[5] <= len(data) for h in loaded), "no part is for writing and running"
    facts = [h for h in heads if h[0] == 2][0]
    dynamic = [p for p in parts if p[1] == 6][0]
    assert (dynamic[4], dynamic[5]) == (facts[2], facts[5]) and dynamic[4] % 8 == 0, "both say where the facts are"
    names = parts[dynamic[6]]
    assert names[1] == 3 and names[4] + names[5] <= len(data), "the names"
    facts = dict(struct.unpack_from("<QQ", data, dynamic[4] + i) for i in range(0, dynamic[5], 16))
    assert facts[5] == names[3] and data[names[4] + facts[14] :].startswith(b"rules.so\0"), "its own name"


class List:
    """How many items, how many there is room for, and where they are."""

    def __init__(self, address, kind):
        self.words = (ctypes.c_int64 * 3).from_address(address)
        self.kind = {"f": ctypes.c_float, "i": ctypes.c_int32, "B": ctypes.c_uint8, "q": ctypes.c_int64}[kind]

    def give(self, items):
        # More room than needed, and never none. Something else stands behind it, which the rules must not touch.
        self.room = len(items) + 5
        self.lent = (self.kind * (self.room + 8))(*items)
        self.behind = bytes(self.lent)[self.room * ctypes.sizeof(self.kind) :]
        self.words[:] = [len(items), self.room, ctypes.addressof(self.lent)]

    def take(self):
        if bytes(self.lent)[self.room * ctypes.sizeof(self.kind) :] != self.behind:
            sys.exit("the rules wrote behind the end of a list")
        count, _, place = self.words
        return list((self.kind * count).from_address(place)) if count else []


class Library:
    def __init__(self, path):
        check_for_android(path)
        self.code = ctypes.CDLL(path)
        self.memory = mmap.mmap(-1, 64 << 20)
        start = ctypes.addressof(ctypes.c_char.from_buffer(self.memory))
        self.table = (ctypes.c_int64 * 8)(start, start + len(self.memory))
        if sys.platform != "win32":
            # Windows wants to know about every stack, so only the others get one.
            self.stack = mmap.mmap(-1, 16 << 20)
            self.table[2] = ctypes.addressof(ctypes.c_char.from_buffer(self.stack)) + len(self.stack)
        self.call("open")
        about = [line.split(" ", 1) for line in text_at(self.table[7]).decode().split("\n")]
        assert about[0][0] == "noira", about[0]
        self.names = [rest for word, rest in about if word == "component"]
        self.events = [rest for word, rest in about if word == "event"]
        self.actions = [rest for word, rest in about if word == "action"]
        self.fields = [rest.split(" ") for word, rest in about if word == "column"]
        # The numbers of a counter once more, with 64 bits.
        self.fields += [[*rest.split(" ")[:2], "exact", rest.split(" ")[2]] for word, rest in about if word == "exact"]
        kinds = ["q"] * 6 + ["f"] + ["B"] * len(self.names) + [ONE[f[2]] for f in self.fields]
        # The last list has the changes to components that only this engine has.
        kinds.append("q")
        places = (ctypes.c_int64 * len(kinds)).from_address(self.table[6])
        self.lists = [List(place, kind) for place, kind in zip(places, kinds)]
        self.has = [[] for _ in self.names]
        self.columns = [[] for _ in self.fields]
        self.ids, self.free = [], []
        self.frame = 0
        self.random = (6364136223846793005 * (self.step() + 0) + self.step()) & WORD

    @staticmethod
    def step():
        return -5441347156697761865 & WORD

    def call(self, name):
        call = getattr(self.code, "rules_" + name)
        call.argtypes, call.restype = [ctypes.c_void_p], ctypes.c_int64
        return call(ctypes.addressof(self.table))

    def event(self, name, held, pressed):
        if name not in self.events:
            return
        kept = []

        def lent(what):
            kept.append(ctypes.create_string_buffer(struct.pack("<q", len(what)) + what))
            return ctypes.addressof(kept[-1])

        columns = []
        for (_, _, kind, use), items in zip(self.fields, self.columns):
            if "r" not in use:
                # The rules don't read these, so anything can be in there.
                items = [{"f": 7e7, "B": 1, "q": 12345}[ONE[kind]]] * len(self.ids)
            elif kind == "text":
                items = [lent(item) for item in items]
            columns.append(items)
        actions = [[lent(a.encode()) for a in self.actions if a in some] for some in (held, pressed)]
        given = [self.ids, self.free, [], *actions, [], [], *self.has, *columns, []]
        for place, items in zip(self.lists, given):
            place.give(items)
        self.table[3], self.table[4], self.table[5] = self.frame, ctypes.c_int64(self.random).value, 0
        if self.call(name) != 0:
            sys.stdout.flush()
            sys.stderr.write(text_at(self.table[5]).decode() + "\n")
            sys.exit(1)
        taken = [place.take() for place in self.lists]
        self.check(taken[-1])
        self.random = self.table[4] & WORD
        old = self.ids
        self.ids, self.free = taken[0], taken[1]
        # Each sound has its volume and then its pitch.
        for name, volume, pitch in zip(taken[5], taken[6][::2], taken[6][1::2]):
            print("sound", text_at(name).decode(), volume, *([] if pitch == 1 else [pitch]))
        self.has = taken[7 : 7 + len(self.names)]
        for i, (part, _, kind, use) in enumerate(self.fields):
            before, now = self.columns[i], []
            for row, item in enumerate(taken[7 + len(self.names) + i]):
                if not self.has[self.names.index(part)][row]:
                    # Nobody may look at this.
                    item = b"" if kind == "text" else 0
                elif not self.new(old, row, use):
                    item = before[row]
                elif kind == "text":
                    item = text_at(item)
                now.append(item)
            self.columns[i] = now

    def check(self, changes):
        """Prints every change to a component that only this engine has, and stops at the first one it doesn't allow."""
        kinds = {f"{part} {name}": kind for part, name, kind, _ in self.fields if kind != "exact"}
        for at in range(0, len(changes), 5):
            what, thing, value, line, col = changes[at : at + 5]
            what = text_at(what).decode()
            if what in kinds:
                kind = kinds[what]
                if kind in ("number", "whole"):
                    value = struct.unpack("<f", struct.pack("<I", value & 0xFFFFFFFF))[0]
                elif kind == "text":
                    value = text_at(value).decode()
                elif kind == "color":
                    value = f"#{value:08x}"
            else:
                value = "is new"
            print(f"{line}:{col}: {what} of {thing & 0xFFFFFFFF}: {value}")
            if what == "Door width" and not value > 0:
                print(f"doors.na:{line}:{col}: Door: `width` must be above 0, got {value}.")
                sys.exit(1)

    def new(self, old, row, use):
        """Whether what the rules left in a row counts. Only a column with a w can change for a thing that was there."""
        return "w" in use or row >= len(old) or old[row] != self.ids[row]

    def move(self):
        at = {(f[0], f[1]): column for f, column in zip(self.fields, self.columns)}
        long = ctypes.c_float(1 / 60).value
        both = [a and b for a, b in zip(self.has[0], self.has[1])]
        for axis in "xy":
            places, speeds = at.get(("Position", axis)), at.get(("Velocity", axis))
            if places is None or speeds is None:
                continue
            for row, moves in enumerate(both):
                if moves:
                    by = ctypes.c_float(speeds[row] * long).value
                    places[row] = ctypes.c_float(places[row] + by).value

    def hash(self):
        out = [struct.pack("<IQI", self.frame, self.random, len(self.free))]
        out += [struct.pack("<I", row) for row in self.free]
        for row, thing in enumerate(self.ids):
            out.append(struct.pack("<I", thing >> 32 & 0xFFFFFFFF))
            for i, name in enumerate(self.names):
                if self.has[i][row]:
                    out.append(struct.pack("<I", i))
                    for (part, _, kind, _), column in zip(self.fields, self.columns):
                        if part == name and kind != "exact":
                            out.append(packed(kind, column[row]))
        value = 14695981039346656037
        for byte in b"".join(out):
            value = (value ^ byte) * 1099511628211 & WORD
        return f"{value:016x}"


def packed(kind, item):
    if kind == "text":
        return struct.pack("<I", len(item)) + item
    if kind == "bool":
        return struct.pack("<I", item)
    if kind == "color":
        return struct.pack(">I", item)
    if kind == "int" and abs(item) > 1 << 24:
        return struct.pack("<i", item)
    return struct.pack("<I", 2143289344) if item != item else struct.pack("<f", item)


def main():
    library, frames = Library(sys.argv[1]), int(sys.argv[2])
    inputs = []
    if len(sys.argv) > 3:
        with open(sys.argv[3], encoding="utf-8") as file:
            inputs = [line.split() for line in file if line.startswith("input ")]
    held = set()
    for frame in range(frames):
        library.frame = frame
        pressed = set()
        for _, at, action in inputs:
            if int(at) == frame:
                if action.endswith(":up"):
                    held.discard(action[:-3])
                elif action not in held:
                    held.add(action)
                    pressed.add(action)
        if frame == 0:
            library.event("start", held, pressed)
        library.event("tick", held, pressed)
        library.move()
        library.event("late", held, pressed)
        library.frame = frame + 1
        print(frame, library.hash())


main()
