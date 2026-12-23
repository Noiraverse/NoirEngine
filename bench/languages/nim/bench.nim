# The four rules in Nim. Usage: bench <rule> <plain|tuned>. See ../README.md for what every version must do.
import std/[algorithm, math, monotimes, os, strformat, strutils, times]

const
  DT = 1'f32 / 60'f32
  PX = 1536'f32
  PY = 764'f32
  Enemies = 10_000
  Shots = 1_000

var sx, sy = 1'i32
proc roll() =
  sx = (sx * 1229 + 1) mod 4096
  sy = (sy * 1013 + 7) mod 2039

var
  hash: uint32
  total: float64
proc add(values: varargs[float32]) =
  var h = 2166136261'u32
  for v in values:
    h = (h xor cast[uint32](v)) * 16777619'u32
    total += v.float64
  hash += h

template median(frames: int, frame: untyped): float64 =
  var times: seq[float64]
  for i in 0 ..< frames:
    let start = getMonoTime()
    frame
    let t = (getMonoTime() - start).inNanoseconds.float64 / 1e6
    if i >= frames div 2: times.add t
  times.sort()
  times[times.len div 2]

# Plain: a list of objects with everything an enemy has, and the rule as a loop.

type
  Enemy = object
    x, y, vx, vy, speed, hp: float32
    target: int32
  Shot = object
    x, y, vx, vy, damage: float32
    life: int32

proc place(vy: float32): seq[Enemy] =
  for _ in 0 ..< Enemies:
    roll()
    result.add Enemy(x: sx.float32 * 0.75, y: sy.float32 * 0.75, vy: vy, speed: 30, hp: 100)
proc move[T](things: var seq[T]) =
  for t in things.mitems:
    t.x += t.vx * DT
    t.y += t.vy * DT
proc walk(e: var Enemy, tx, ty: float32) =
  let
    dx = tx - e.x
    dy = ty - e.y
    far = sqrt(dx * dx + dy * dy)
  if far > 4:
    e.vx = dx / far * e.speed
    e.vy = dy / far * e.speed
  else:
    e.vx = 0
    e.vy = 0
proc addAll[T](things: seq[T]) =
  for t in things: add(t.x, t.y, t.vx, t.vy)

proc chasePlain(): float64 =
  var list = place(0)
  result = median(600):
    for e in list.mitems: walk(e, PX, PY)
    move(list)
  addAll(list)
proc followPlain(): float64 =
  var list = place(0)
  for e in list.mitems:
    roll()
    e.target = sx * 625 div 256
  result = median(600):
    for e in list.mitems:
      let at = e.target
      walk(e, list[at].x, list[at].y)
    move(list)
  addAll(list)
proc hitsPlain(): float64 =
  var
    list = place(15)
    shots: seq[Shot]
  for _ in 0 ..< Shots:
    roll()
    shots.add Shot(x: sx.float32 * 0.75, y: sy.float32 * 0.75, vx: 60, damage: 1)
  result = median(120):
    for s in shots:
      for e in list.mitems:
        let
          dx = e.x - s.x
          dy = e.y - s.y
        if dx * dx + dy * dy < 64: e.hp -= s.damage
    move(list)
    move(shots)
  for e in list: add(e.x, e.y, e.hp)
proc sprayPlain(): float64 =
  var shots: seq[Shot]
  result = median(600):
    for _ in 0 ..< 100:
      roll()
      shots.add Shot(x: PX, y: PY, vx: (sx - 2048).float32 * 0.125, vy: (sy - 1019).float32 * 0.25, damage: 1, life: 64 + sx div 64)
    var kept = 0
    for i in 0 ..< shots.len:
      if shots[i].life <= 1: continue
      shots[kept] = shots[i]
      dec shots[kept].life
      inc kept
    shots.setLen kept
    move(shots)
  addAll(shots)

# Tuned: one list per field, four at a time with SSE2, a grid for the hits, and dead shots swapped with the last one.

{.push header: "emmintrin.h".}
type F4 {.importc: "__m128", bycopy.} = object
proc loadu(at: ptr float32): F4 {.importc: "_mm_loadu_ps".}
proc storeu(at: ptr float32, v: F4) {.importc: "_mm_storeu_ps".}
proc all4(v: float32): F4 {.importc: "_mm_set1_ps".}
proc four(a, b, c, d: float32): F4 {.importc: "_mm_setr_ps".}
proc `+`(a, b: F4): F4 {.importc: "_mm_add_ps".}
proc `-`(a, b: F4): F4 {.importc: "_mm_sub_ps".}
proc `*`(a, b: F4): F4 {.importc: "_mm_mul_ps".}
proc `/`(a, b: F4): F4 {.importc: "_mm_div_ps".}
proc `and`(a, b: F4): F4 {.importc: "_mm_and_ps".}
proc more(a, b: F4): F4 {.importc: "_mm_cmpgt_ps".}
proc sqrt(v: F4): F4 {.importc: "_mm_sqrt_ps".}
{.pop.}

type Columns = object
  x, y, vx, vy: seq[float32]

proc push(c: var Columns, x, y, vx, vy: float32) =
  c.x.add x
  c.y.add y
  c.vx.add vx
  c.vy.add vy
proc placed(count: int, vx, vy: float32): Columns =
  for _ in 0 ..< count:
    roll()
    result.push(sx.float32 * 0.75, sy.float32 * 0.75, vx, vy)
proc filled(count: int, value: float32): seq[float32] =
  result = newSeq[float32](count)
  for v in result.mitems: v = value
proc go(at: var seq[float32], v: seq[float32]) =
  let n = at.len
  var i = 0
  while i + 4 <= n:
    storeu(addr at[i], loadu(addr at[i]) + loadu(addr v[i]) * all4(DT))
    i += 4
  while i < n:
    at[i] += v[i] * DT
    inc i
proc move(c: var Columns) =
  go(c.x, c.vx)
  go(c.y, c.vy)
# Enemies is a multiple of four, so there are no leftovers.
proc walk4(c: var Columns, speed: seq[float32], i: int, tx, ty: F4) {.inline.} =
  let
    dx = tx - loadu(addr c.x[i])
    dy = ty - loadu(addr c.y[i])
    far = sqrt(dx * dx + dy * dy)
    moves = more(far, all4(4))
    s = loadu(addr speed[i])
  storeu(addr c.vx[i], moves and dx / far * s)
  storeu(addr c.vy[i], moves and dy / far * s)
proc sum(c: Columns) =
  for i in 0 ..< c.x.len: add(c.x[i], c.y[i], c.vx[i], c.vy[i])

proc chaseTuned(): float64 =
  var c = placed(Enemies, 0, 0)
  let speed = filled(Enemies, 30)
  result = median(600):
    for i in countup(0, Enemies - 1, 4): c.walk4(speed, i, all4(PX), all4(PY))
    c.move()
  c.sum()
proc followTuned(): float64 =
  var
    c = placed(Enemies, 0, 0)
    target: seq[int32]
  let speed = filled(Enemies, 30)
  for _ in 0 ..< Enemies:
    roll()
    target.add sx * 625 div 256
  result = median(600):
    for i in countup(0, Enemies - 1, 4):
      let (p, q, r, s) = (target[i], target[i + 1], target[i + 2], target[i + 3])
      c.walk4(speed, i, four(c.x[p], c.x[q], c.x[r], c.x[s]), four(c.y[p], c.y[q], c.y[r], c.y[s]))
    c.move()
  c.sum()
proc hitsTuned(): float64 =
  const
    W = 100
    H = 50
    Side = 1'f32 / 32
  var
    c = placed(Enemies, 0, 15)
    hp = filled(Enemies, 100)
    s = placed(Shots, 60, 0)
    start = newSeq[int32](W * H + 1)
    items, cell = newSeq[int32](Enemies)
  let damage = filled(Shots, 1)
  result = median(120):
    for first in start.mitems: first = 0
    for i in 0 ..< Enemies:
      cell[i] = (c.y[i] * Side).int32 * W + (c.x[i] * Side).int32
      inc start[cell[i]]
    var n = 0'i32
    for first in start.mitems:
      n += first
      first = n
    for i in countdown(Enemies - 1, 0):
      dec start[cell[i]]
      items[start[cell[i]]] = i.int32
    for k in 0 ..< Shots:
      let
        x = s.x[k]
        y = s.y[k]
        left = max(0, ((x - 8) * Side).int32)
        right = min(W - 1, ((x + 8) * Side).int32)
      for row in max(0, ((y - 8) * Side).int32) .. min(H - 1, ((y + 8) * Side).int32):
        for at in start[row * W + left] ..< start[row * W + right + 1]:
          let
            i = items[at]
            dx = c.x[i] - x
            dy = c.y[i] - y
          if dx * dx + dy * dy < 64: hp[i] -= damage[k]
    c.move()
    s.move()
  for i in 0 ..< Enemies: add(c.x[i], c.y[i], hp[i])
proc sprayTuned(): float64 =
  var
    c: Columns
    life: seq[int32]
  result = median(600):
    for _ in 0 ..< 100:
      roll()
      c.push(PX, PY, (sx - 2048).float32 * 0.125, (sy - 1019).float32 * 0.25)
      life.add 64 + sx div 64
    var i = 0
    while i < life.len:
      dec life[i]
      if life[i] > 0:
        inc i
        continue
      # The last one comes here and takes its turn next.
      c.x.del i
      c.y.del i
      c.vx.del i
      c.vy.del i
      life.del i
    c.move()
  c.sum()

let tuned = paramStr(2) == "tuned"
let t = case paramStr(1)
  of "chase": (if tuned: chaseTuned() else: chasePlain())
  of "follow": (if tuned: followTuned() else: followPlain())
  of "hits": (if tuned: hitsTuned() else: hitsPlain())
  of "spray": (if tuned: sprayTuned() else: sprayPlain())
  else: quit(2)
echo &"{t:.6f} {hash.toHex(8).toLowerAscii} {total:.3f}"
