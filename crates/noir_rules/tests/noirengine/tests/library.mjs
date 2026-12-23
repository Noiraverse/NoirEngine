// The same as library.py for a library that was built with `--for web`: node library.mjs LIBRARY FRAMES [REPLAY]
//
// A page does it like this too. The engine and the rules share one memory. When rules stop with a mistake, the call ends
// in a trap, and the table says what is wrong.
import fs from "node:fs";

const [file, frames, replay] = process.argv.slice(2);
const memory = new WebAssembly.Memory({ initial: 1200 });
const view = new DataView(memory.buffer);
const bytes = new Uint8Array(memory.buffer);

const module = new WebAssembly.Module(fs.readFileSync(file));
const size = Number(Buffer.from(WebAssembly.Module.customSections(module, "noira")[0]).toString());
// The library is anywhere but at 0, then the table, what the rules may use, and what is lent to them for one event.
const base = 4096;
const table = (base + size + 15) & ~15;
const free = table + 64;
const lent = 70000000;
const rules = new WebAssembly.Instance(module, {
  engine: { memory, base: new WebAssembly.Global({ value: "i32", mutable: false }, base) },
}).exports;

const get = (at) => Number(view.getBigInt64(at, true));
const set = (at, n) => view.setBigInt64(at, BigInt(n), true);
const textAt = (at) => Buffer.from(bytes.slice(at + 8, at + 8 + get(at)));

function call(name) {
  try {
    return rules["rules_" + name](table);
  } catch (trap) {
    if (!(trap instanceof WebAssembly.RuntimeError) || get(table + 40) === 0) throw trap;
    return 1;
  }
}

set(table, free);
set(table + 8, lent);
call("open");
const about = textAt(get(table + 56)).toString().split("\n");
const all = (word) => about.filter((line) => line.startsWith(word + " ")).map((line) => line.slice(word.length + 1));
const [names, events, actions] = [all("component"), all("event"), all("action")];
const fields = all("column").map((line) => line.split(" "));
// The numbers of a counter once more, with 64 bits.
all("exact").forEach((line) => fields.push([...line.split(" ").slice(0, 2), "exact", line.split(" ")[2]]));

const float = { size: 4, get: (at) => view.getFloat32(at, true), set: (at, n) => view.setFloat32(at, n, true), junk: 7e7 };
const int = { size: 4, get: (at) => view.getInt32(at, true), set: (at, n) => view.setInt32(at, n, true), junk: -7 };
const bool = { size: 1, get: (at) => bytes[at], set: (at, n) => (bytes[at] = n), junk: 1 };
const long = { size: 8, get, set, junk: 12345 };
const id = { size: 8, get: (at) => view.getBigInt64(at, true), set, junk: 0n };
const kinds = { number: float, whole: float, int, bool, color: long, text: long, exact: id };
const items = [id, long, id, long, long, long, float, ...names.map(() => bool), ...fields.map((f) => kinds[f[2]])];
const places = items.map((_, i) => get(get(table + 48) + i * 8));

let ids = [];
let freeRows = [];
let has = names.map(() => []);
let columns = fields.map(() => []);
let random = BigInt.asUintN(64, 6364136223846793005n * -5441347156697761865n - 5441347156697761865n);

function event(name, frame, held, pressed) {
  if (!events.includes(name)) return;
  let next = lent;
  const room = (count) => {
    const at = next;
    next = (next + count + 15) & ~7;
    return at;
  };
  const lend = (what) => {
    const at = room(8 + what.length);
    set(at, what.length);
    bytes.set(what, at + 8);
    return at;
  };
  const asked = (some) => actions.filter((a) => some.has(a)).map((a) => lend(Buffer.from(a)));
  const given = columns.map((column, i) => {
    // The rules don't read these, so anything can be in there.
    if (!fields[i][3].includes("r")) return ids.map(() => items[7 + names.length + i].junk);
    return fields[i][2] === "text" ? column.map(lend) : column;
  });
  [ids, freeRows, [], asked(held), asked(pressed), [], [], ...has, ...given].forEach((list, i) => {
    const at = room((list.length + 5) * items[i].size);
    // The rules may read a little more than there is, but it can't matter what that is.
    bytes.fill(171, at, at + (list.length + 5) * items[i].size + 8);
    list.forEach((item, j) => items[i].set(at + j * items[i].size, item));
    [list.length, list.length + 5, at].forEach((n, j) => set(places[i] + j * 8, n));
  });
  set(table + 24, frame);
  view.setBigUint64(table + 32, random, true);
  set(table + 40, 0);
  if (call(name) !== 0) {
    console.log(textAt(get(table + 40)).toString());
    process.exit(1);
  }
  const taken = places.map((place, i) =>
    Array.from({ length: get(place) }, (_, j) => items[i].get(get(place + 16) + j * items[i].size)),
  );
  random = view.getBigUint64(table + 32, true);
  const old = ids;
  [ids, freeRows] = taken;
  // Each sound has its volume and then its pitch.
  taken[5].forEach((sound, i) => {
    const [volume, pitch] = [taken[6][2 * i], taken[6][2 * i + 1]];
    console.log("sound", textAt(sound).toString(), volume, ...(pitch === 1 ? [] : [pitch]));
  });
  has = taken.slice(7, 7 + names.length);
  columns = fields.map(([part, , kind, use], i) =>
    taken[7 + names.length + i].map((item, row) => {
      // Nobody may look at what a thing doesn't have.
      if (!has[names.indexOf(part)][row]) return { text: Buffer.alloc(0), exact: 0n }[kind] ?? 0;
      // Only a column with a w can change for a thing that was there.
      if (!use.includes("w") && old[row] === ids[row]) return columns[i][row];
      return kind === "text" ? textAt(item) : item;
    }),
  );
}

function move() {
  for (const axis of ["x", "y"]) {
    const [to, by] = ["Position", "Velocity"].map((p) => columns[fields.findIndex((f) => f[0] === p && f[1] === axis)]);
    to.forEach((at, row) => {
      if (has[0][row] && has[1][row]) to[row] = Math.fround(at + Math.fround(by[row] * Math.fround(1 / 60)));
    });
  }
}

function hash(frame) {
  let out = 14695981039346656037n;
  const byte = (n) => (out = BigInt.asUintN(64, (out ^ BigInt(n)) * 1099511628211n));
  const four = (n) => [0, 8, 16, 24].forEach((by) => byte((n >>> by) & 255));
  const word = new DataView(new ArrayBuffer(4));
  four(frame);
  four(Number(random & 0xffffffffn));
  four(Number(random >> 32n));
  four(freeRows.length);
  freeRows.forEach(four);
  ids.forEach((thing, row) => {
    four(Number(BigInt.asUintN(32, thing >> 32n)));
    names.forEach((name, i) => {
      if (!has[i][row]) return;
      four(i);
      fields.forEach(([part, , kind], j) => {
        const item = columns[j][row];
        if (part !== name || kind === "exact") return;
        if (kind === "text") {
          four(item.length);
          item.forEach(byte);
        } else if (kind === "color") {
          [24, 16, 8, 0].forEach((by) => byte((item >>> by) & 255));
        } else if (kind === "bool") {
          four(item);
        } else if (kind === "int" && Math.abs(item) > 1 << 24) {
          four(item);
        } else {
          word.setFloat32(0, item);
          four(item !== item ? 2143289344 : word.getUint32(0));
        }
      });
    });
  });
  return out.toString(16).padStart(16, "0");
}

const lines = replay ? fs.readFileSync(replay, "utf8").split(/\r?\n/) : [];
const inputs = lines.filter((line) => line.startsWith("input ")).map((line) => line.split(" "));
const held = new Set();
for (let frame = 0; frame < Number(frames); frame++) {
  const pressed = new Set();
  for (const [, at, action] of inputs) {
    if (Number(at) !== frame) continue;
    if (action.endsWith(":up")) held.delete(action.slice(0, -3));
    else if (!held.has(action)) {
      held.add(action);
      pressed.add(action);
    }
  }
  if (frame === 0) event("start", frame, held, pressed);
  event("tick", frame, held, pressed);
  move();
  event("late", frame, held, pressed);
  console.log(frame, hash(frame + 1));
}
