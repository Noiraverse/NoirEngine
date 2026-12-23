// The four rules and the game in Odin. Usage: bench <rule> <plain|tuned>. See ../README.md for what every version must do.
package bench

import "base:intrinsics"
import "core:fmt"
import "core:math"
import "core:os"
import "core:simd"
import "core:slice"
import "core:time"

DT: f32 : 1.0 / 60.0
PX: f32 : 1536
PY: f32 : 764
ENEMIES :: 10_000
SHOTS :: 1_000

Dice :: struct {
	sx, sy: i32,
}
roll :: proc(d: ^Dice) {
	d.sx = (d.sx * 1229 + 1) % 4096
	d.sy = (d.sy * 1013 + 7) % 2039
}

hash: u32
total: f64
add :: proc(values: ..f32) {
	h: u32 = 2166136261
	for v in values {
		h = (h ~ transmute(u32)v) * 16777619
		total += f64(v)
	}
	hash += h
}

// Each rule is a game with its own data, and a procedure that plays one frame of it.
median :: proc(frames: int, game: ^$T, frame: proc(game: ^T)) -> f64 {
	times: [dynamic]f64
	for i in 0 ..< frames {
		start := time.tick_now()
		frame(game)
		t := time.duration_milliseconds(time.tick_since(start))
		if i >= frames / 2 do append(&times, t)
	}
	slice.sort(times[:])
	return times[len(times) / 2]
}

// Plain: a list of structs with everything an enemy has, and the rule as a loop.

Enemy :: struct {
	x, y, vx, vy, speed, hp: f32,
	target:                  int,
}
Shot :: struct {
	x, y, vx, vy, damage: f32,
	life:                 i32,
}
Plain :: struct {
	dice:    Dice,
	enemies: [dynamic]Enemy,
	shots:   [dynamic]Shot,
}

plain :: proc(vy: f32 = 0) -> (g: Plain) {
	g.dice = {1, 1}
	for _ in 0 ..< ENEMIES {
		roll(&g.dice)
		append(&g.enemies, Enemy{x = f32(g.dice.sx) * 0.75, y = f32(g.dice.sy) * 0.75, vy = vy, speed = 30, hp = 100})
	}
	return
}
move :: proc(things: []$T) {
	for &t in things {
		t.x += t.vx * DT
		t.y += t.vy * DT
	}
}
walk :: proc(e: ^Enemy, tx, ty: f32) {
	dx, dy := tx - e.x, ty - e.y
	far := math.sqrt(dx * dx + dy * dy)
	if far > 4 {
		e.vx = dx / far * e.speed
		e.vy = dy / far * e.speed
	} else {
		e.vx, e.vy = 0, 0
	}
}
add_all :: proc(things: []$T) {
	for t in things do add(t.x, t.y, t.vx, t.vy)
}

chase_plain :: proc(frames: int) -> f64 {
	g := plain()
	t := median(frames, &g, proc(g: ^Plain) {
		for &e in g.enemies do walk(&e, PX, PY)
		move(g.enemies[:])
	})
	add_all(g.enemies[:])
	return t
}
follow_plain :: proc(frames: int) -> f64 {
	g := plain()
	for &e in g.enemies {
		roll(&g.dice)
		e.target = int(g.dice.sx * 625 / 256)
	}
	t := median(frames, &g, proc(g: ^Plain) {
		for &e in g.enemies {
			target := &g.enemies[e.target]
			walk(&e, target.x, target.y)
		}
		move(g.enemies[:])
	})
	add_all(g.enemies[:])
	return t
}
hits_plain :: proc(frames: int) -> f64 {
	g := plain(15)
	for _ in 0 ..< SHOTS {
		roll(&g.dice)
		append(&g.shots, Shot{x = f32(g.dice.sx) * 0.75, y = f32(g.dice.sy) * 0.75, vx = 60, damage = 1})
	}
	t := median(frames, &g, proc(g: ^Plain) {
		for s in g.shots {
			for &e in g.enemies {
				dx, dy := e.x - s.x, e.y - s.y
				if dx * dx + dy * dy < 64 do e.hp -= s.damage
			}
		}
		move(g.enemies[:])
		move(g.shots[:])
	})
	for e in g.enemies do add(e.x, e.y, e.hp)
	return t
}
spray_plain :: proc(frames: int) -> f64 {
	g := Plain {
		dice = {1, 1},
	}
	t := median(frames, &g, proc(g: ^Plain) {
		for _ in 0 ..< 100 {
			roll(&g.dice)
			vx, vy := f32(g.dice.sx - 2048) * 0.125, f32(g.dice.sy - 1019) * 0.25
			append(&g.shots, Shot{PX, PY, vx, vy, 1, 64 + g.dice.sx / 64})
		}
		kept := 0
		for s in g.shots {
			if s.life <= 1 do continue
			g.shots[kept] = s
			g.shots[kept].life -= 1
			kept += 1
		}
		resize(&g.shots, kept)
		move(g.shots[:])
	})
	add_all(g.shots[:])
	return t
}

// Tuned: one list per field, four at a time with #simd, a grid for the hits, and dead shots swapped with the last one.

F4 :: #simd[4]f32

Columns :: struct {
	x, y, vx, vy: [dynamic]f32,
}
W :: 100
H :: 50
SIDE: f32 : 1.0 / 32.0
Tuned :: struct {
	dice:               Dice,
	enemies, shots:     Columns,
	speed, hp, damage:  []f32,
	target:             []i32,
	life:               [dynamic]i32,
	start, items, cell: []i32,
}

load :: #force_inline proc(column: []f32, i: int) -> F4 {
	return simd.from_slice(F4, column[i:i + 4])
}
store :: #force_inline proc(column: []f32, i: int, value: F4) {
	(^[4]f32)(raw_data(column[i:i + 4]))^ = simd.to_array(value)
}
push :: proc(c: ^Columns, x, y, vx, vy: f32) {
	append(&c.x, x)
	append(&c.y, y)
	append(&c.vx, vx)
	append(&c.vy, vy)
}
remove :: proc(c: ^Columns, i: int) {
	unordered_remove(&c.x, i)
	unordered_remove(&c.y, i)
	unordered_remove(&c.vx, i)
	unordered_remove(&c.vy, i)
}
placed :: proc(dice: ^Dice, n: int, vx, vy: f32) -> (c: Columns) {
	for _ in 0 ..< n {
		roll(dice)
		push(&c, f32(dice.sx) * 0.75, f32(dice.sy) * 0.75, vx, vy)
	}
	return
}
filled :: proc(n: int, value: f32) -> []f32 {
	column := make([]f32, n)
	slice.fill(column, value)
	return column
}
tuned :: proc(vy: f32 = 0) -> (g: Tuned) {
	g.dice = {1, 1}
	g.enemies = placed(&g.dice, ENEMIES, 0, vy)
	g.speed = filled(ENEMIES, 30)
	return
}
go :: proc(at, v: []f32) {
	fours := len(at) / 4 * 4
	for i := 0; i < fours; i += 4 do store(at, i, load(at, i) + load(v, i) * F4(DT))
	for i in fours ..< len(at) do at[i] += v[i] * DT
}
move_columns :: proc(c: ^Columns) {
	go(c.x[:], c.vx[:])
	go(c.y[:], c.vy[:])
}
// ENEMIES is a multiple of four, so there are no leftovers.
walk4 :: #force_inline proc(g: ^Tuned, i: int, tx, ty: F4) {
	c := &g.enemies
	dx, dy := tx - load(c.x[:], i), ty - load(c.y[:], i)
	far := simd.sqrt(dx * dx + dy * dy)
	moves, speed := simd.lanes_gt(far, F4(4)), load(g.speed, i)
	store(c.vx[:], i, simd.select(moves, dx / far * speed, F4(0)))
	store(c.vy[:], i, simd.select(moves, dy / far * speed, F4(0)))
}
add_columns :: proc(c: Columns) {
	for i in 0 ..< len(c.x) do add(c.x[i], c.y[i], c.vx[i], c.vy[i])
}

chase_tuned :: proc(frames: int) -> f64 {
	g := tuned()
	t := median(frames, &g, proc(g: ^Tuned) {
		for i := 0; i < ENEMIES; i += 4 do walk4(g, i, F4(PX), F4(PY))
		move_columns(&g.enemies)
	})
	add_columns(g.enemies)
	return t
}
follow_tuned :: proc(frames: int) -> f64 {
	g := tuned()
	g.target = make([]i32, ENEMIES)
	for &t in g.target {
		roll(&g.dice)
		t = g.dice.sx * 625 / 256
	}
	t := median(frames, &g, proc(g: ^Tuned) {
		four :: #force_inline proc(column: []f32, at: []i32) -> F4 {
			return F4{column[at[0]], column[at[1]], column[at[2]], column[at[3]]}
		}
		for i := 0; i < ENEMIES; i += 4 {
			at := g.target[i:i + 4]
			walk4(g, i, four(g.enemies.x[:], at), four(g.enemies.y[:], at))
		}
		move_columns(&g.enemies)
	})
	add_columns(g.enemies)
	return t
}
hits_tuned :: proc(frames: int) -> f64 {
	g := tuned(15)
	g.hp = filled(ENEMIES, 100)
	g.shots = placed(&g.dice, SHOTS, 60, 0)
	g.damage = filled(SHOTS, 1)
	g.start = make([]i32, W * H + 1)
	g.items = make([]i32, ENEMIES)
	g.cell = make([]i32, ENEMIES)
	t := median(frames, &g, proc(g: ^Tuned) {
		xs, ys := g.enemies.x[:], g.enemies.y[:]
		slice.zero(g.start)
		for &cell, i in g.cell {
			cell = i32(ys[i] * SIDE) * W + i32(xs[i] * SIDE)
			g.start[cell] += 1
		}
		n: i32
		for &first in g.start {
			n += first
			first = n
		}
		#reverse for cell, i in g.cell {
			g.start[cell] -= 1
			g.items[g.start[cell]] = i32(i)
		}
		for damage, k in g.damage {
			x, y := g.shots.x[k], g.shots.y[k]
			left, right := max(0, i32((x - 8) * SIDE)), min(W - 1, i32((x + 8) * SIDE))
			top, bottom := max(0, i32((y - 8) * SIDE)), min(H - 1, i32((y + 8) * SIDE))
			for row in top ..= bottom {
				for i in g.items[g.start[row * W + left]:g.start[row * W + right + 1]] {
					dx, dy := xs[i] - x, ys[i] - y
					if dx * dx + dy * dy < 64 do g.hp[i] -= damage
				}
			}
		}
		move_columns(&g.enemies)
		move_columns(&g.shots)
	})
	for hp, i in g.hp do add(g.enemies.x[i], g.enemies.y[i], hp)
	return t
}
spray_tuned :: proc(frames: int) -> f64 {
	g := Tuned {
		dice = {1, 1},
	}
	t := median(frames, &g, proc(g: ^Tuned) {
		c := &g.shots
		for _ in 0 ..< 100 {
			roll(&g.dice)
			push(c, PX, PY, f32(g.dice.sx - 2048) * 0.125, f32(g.dice.sy - 1019) * 0.25)
			append(&g.life, 64 + g.dice.sx / 64)
		}
		for i := 0; i < len(g.life); {
			g.life[i] -= 1
			if g.life[i] > 0 {
				i += 1
				continue
			}
			// The last one comes here and takes its turn next.
			remove(c, i)
			unordered_remove(&g.life, i)
		}
		move_columns(c)
	})
	add_columns(g.shots)
	return t
}

// The whole game: 10,000 enemies hunt a player who fires 100 shots a frame. See `game` in the README.

ACROSS :: 96
DOWN :: 48

Hero :: struct {
	x, y, vx, vy: f32,
}
HERO :: Hero{PX, PY, 90, 60}
turn :: proc(h: ^Hero) {
	if h.x > 2400 do h.vx = -90
	if h.x < 600 do h.vx = 90
	if h.y > 1100 do h.vy = -60
	if h.y < 400 do h.vy = 60
}
step :: proc(h: ^Hero) {
	h.x += h.vx * DT
	h.y += h.vy * DT
}
// The cells of the grid, along one side, that something within reach can be in. Empty when it's off the map.
cells :: #force_inline proc(at, within: f32, end: i32) -> (from, to: i32) {
	return max(0, i32((at - within) * SIDE)), min(end, i32((at + within) * SIDE) + 1)
}
spark :: proc(i: int) -> (vx, vy: f32) {
	return f32(i / 2) * 40 - 60, f32(i % 2) * 100 - 50
}

Game_Plain :: struct {
	dice:                 Dice,
	hero:                 Hero,
	missing, score, hurt: int,
	enemies:              [dynamic]Enemy,
	shots, sparks:        [dynamic]Shot,
	grid:                 [][dynamic]i32,
}
age :: proc(things: ^[dynamic]Shot) {
	kept := 0
	for s in things {
		if s.life <= 1 do continue
		things[kept] = s
		things[kept].life -= 1
		kept += 1
	}
	resize(things, kept)
}
shot_hits :: proc(g: ^Game_Plain, s: Shot) -> (hit: bool) {
	top, bottom := cells(s.y, 8, DOWN)
	left, right := cells(s.x, 8, ACROSS)
	for row in top ..< bottom {
		for column in left ..< right {
			for i in g.grid[row * ACROSS + column] {
				e := &g.enemies[i]
				dx, dy := e.x - s.x, e.y - s.y
				if dx * dx + dy * dy < 64 {
					e.hp -= s.damage
					hit = true
				}
			}
		}
	}
	return
}
game_plain :: proc(frames: int) -> f64 {
	g := Game_Plain {
		dice    = {1, 1},
		hero    = HERO,
		missing = ENEMIES,
		grid    = make([][dynamic]i32, ACROSS * DOWN),
	}
	t := median(frames, &g, proc(g: ^Game_Plain) {
		for _ in 0 ..< g.missing {
			roll(&g.dice)
			append(&g.enemies, Enemy{x = f32(g.dice.sx) * 0.75, y = f32(g.dice.sy) * 0.75, speed = 60, hp = 3})
		}
		g.missing = 0
		turn(&g.hero)
		for &cell in g.grid do clear(&cell)
		for e, i in g.enemies do append(&g.grid[i32(e.y * SIDE) * ACROSS + i32(e.x * SIDE)], i32(i))
		enemies := g.enemies[:]
		for &e in enemies {
			crowd := 0
			x, y := e.x, e.y
			top, bottom := cells(e.y, 16, DOWN)
			left, right := cells(e.x, 16, ACROSS)
			for row in top ..< bottom {
				for column in left ..< right {
					for i in g.grid[row * ACROSS + column] {
						dx, dy := enemies[i].x - x, enemies[i].y - y
						crowd += int(dx * dx + dy * dy < 256)
					}
				}
			}
			dx, dy := g.hero.x - e.x, g.hero.y - e.y
			far, speed := math.sqrt(dx * dx + dy * dy), e.speed / f32(crowd)
			e.vx = dx / far * speed if far > 4 else 0
			e.vy = dy / far * speed if far > 4 else 0
		}
		for _ in 0 ..< 100 {
			roll(&g.dice)
			vx, vy := f32(g.dice.sx - 2048) * 0.125, f32(g.dice.sy - 1019) * 0.25
			append(&g.shots, Shot{g.hero.x, g.hero.y, vx, vy, 1, 64 + g.dice.sx / 64})
		}
		kept := 0
		for s in g.shots {
			if shot_hits(g, s) || s.life <= 1 do continue
			g.shots[kept] = s
			g.shots[kept].life -= 1
			kept += 1
		}
		resize(&g.shots, kept)
		kept = 0
		for e in g.enemies {
			dx, dy := g.hero.x - e.x, g.hero.y - e.y
			if e.hp <= 0 {
				g.score += 1
				for i in 0 ..< 8 {
					vx, vy := spark(i)
					append(&g.sparks, Shot{e.x, e.y, vx, vy, 0, 30})
				}
			} else if dx * dx + dy * dy < 144 {
				g.hurt += 1
			} else {
				g.enemies[kept] = e
				kept += 1
				continue
			}
			g.missing += 1
		}
		resize(&g.enemies, kept)
		age(&g.sparks)
		step(&g.hero)
		move(g.enemies[:])
		move(g.shots[:])
		move(g.sparks[:])
	})
	for e in g.enemies do add(e.x, e.y, e.vx, e.vy, e.hp)
	add_all(g.shots[:])
	add_all(g.sparks[:])
	add(f32(g.score), f32(g.hurt))
	return t
}

// Squares a little larger than the farthest search, with empty ones around them. So the enemies within 16 are always in
// 3 by 3 squares, and those within 8 in 2 by 2.
PER :: 1.0 / 16.016
WIDE :: 3072 / 16 + 5
HIGH :: 1536 / 16 + 5
Room :: [ENEMIES + 16]f32 // to read past the end

// The enemies, kept in the order of the squares they are in, so that a search reads them from one stretch of memory.
Sorted :: struct {
	// Where each square's enemies start, one further along: square s starts at first[s - 1].
	first:         [WIDE * HIGH]u32,
	square:        [ENEMIES]i32,
	// The speed isn't here, because it is always 60.
	lists:         [2]struct {
		x, y, hp: Room,
	},
	vx, vy:        Room,
	now:           int,
}
sort_enemies :: proc(e: ^Sorted) {
	old := &e.lists[e.now]
	e.now = 1 - e.now
	to := &e.lists[e.now]
	e.first = {}
	for i := 0; i < ENEMIES; i += 4 {
		four := squares(load(old.x[:], i), load(old.y[:], i), 0, 1)
		for square, k in four {
			e.square[i + k] = square
			e.first[square] += 1
		}
	}
	n: u32
	for &f in e.first {
		here := f
		f = n
		n += here
	}
	for square, i in e.square {
		at := e.first[square]
		e.first[square] += 1
		to.x[at] = old.x[i]
		to.y[at] = old.y[i]
		to.hp[at] = old.hp[i]
	}
}
// The first of the squares to search for four places, or their own squares when reach is 0 and span 1.
squares :: #force_inline proc(x, y: F4, $reach: f32, $span: int) -> [4]i32 {
	START :: 2 - reach * PER
	column := simd.min(simd.max(x * F4(PER) + F4(START), F4(1)), F4(WIDE - span))
	row := simd.min(simd.max(y * F4(PER) + F4(START), F4(1)), F4(HIGH - span))
	// Small enough for a multiplication of 16 bits, which every processor can do for all of them at once.
	line := transmute(#simd[4]i32)(transmute(#simd[8]i16)(#simd[4]i32)(row) * (#simd[8]i16)(i16(WIDE)))
	return simd.to_array(line + (#simd[4]i32)(column))
}
// A bit for each of the four from `at` on that are within reach and before `to`.
look :: #force_inline proc(xs, ys: ^Room, at, to: uint, x, y, reach: F4) -> u32 {
	dx := intrinsics.unaligned_load((^F4)(&xs[at])) - x
	dy := intrinsics.unaligned_load((^F4)(&ys[at])) - y
	bits := u32(transmute(u8)simd.extract_msbs(simd.lanes_lt(dx * dx + dy * dy, reach)))
	return bits &~ u32(max(u64) << min(to - at, 32))
}
// The first four in every line are looked at without asking whether there are any, because a wrong guess of the
// processor costs more.
count_near :: #force_inline proc(e: ^Sorted, px, py: f32, square: i32) -> (n: i32) {
	now := &e.lists[e.now]
	x, y, reach := F4(px), F4(py), F4(256)
	#unroll for line in 0 ..< i32(3) {
		at, to := uint(e.first[square + line * WIDE - 1]), uint(e.first[square + line * WIDE + 2])
		for {
			// How many bits are set, from a table, because not every processor has an instruction for it.
			n += i32(u64(0x4332322132212110) >> (look(&now.x, &now.y, at, to, x, y, reach) * 4)) & 7
			at += 4
			if at >= to do break
		}
	}
	return
}
// A shot that hits is in its last frame.
hit_near :: #force_inline proc(e: ^Sorted, px, py: f32, square: i32, life: ^i32) {
	now := &e.lists[e.now]
	x, y, reach := F4(px), F4(py), F4(64)
	#unroll for line in 0 ..< i32(2) {
		at, to := uint(e.first[square + line * WIDE - 1]), uint(e.first[square + line * WIDE + 1])
		for {
			for bits := look(&now.x, &now.y, at, to, x, y, reach); bits != 0; bits &= bits - 1 {
				now.hp[at + uint(intrinsics.count_trailing_zeros(bits))] -= 1
				life^ = 1
			}
			at += 4
			if at >= to do break
		}
	}
}
Game_Tuned :: struct {
	dice:                 Dice,
	hero:                 Hero,
	missing, score, hurt: int,
	enemies:              ^Sorted,
	dead:                 [dynamic]int,
	shots, sparks:        Columns,
	life, spark_life:     [dynamic]i32,
}
// Takes one off every life and removes those that have none left.
age_columns :: proc(c: ^Columns, life: ^[dynamic]i32, dead: ^[dynamic]int) {
	i := 0
	for ; i + 4 <= len(life); i += 4 {
		four := (^#simd[4]i32)(&life[i])
		left := intrinsics.unaligned_load(four) - (#simd[4]i32)(i32(1))
		intrinsics.unaligned_store(four, left)
		bits := transmute(u8)simd.extract_msbs(simd.lanes_le(left, (#simd[4]i32)(i32(0))))
		for ; bits != 0; bits &= bits - 1 do append(dead, i + int(intrinsics.count_trailing_zeros(bits)))
	}
	for ; i < len(life); i += 1 {
		life[i] -= 1
		if life[i] <= 0 do append(dead, i)
	}
	#reverse for at in dead {
		remove(c, at)
		unordered_remove(life, at)
	}
	clear(dead)
}
game_tuned :: proc(frames: int) -> f64 {
	g := Game_Tuned {
		dice    = {1, 1},
		hero    = HERO,
		missing = ENEMIES,
		enemies = new(Sorted),
	}
	t := median(frames, &g, proc(g: ^Game_Tuned) {
		e, s := g.enemies, &g.shots
		for i in ENEMIES - g.missing ..< ENEMIES {
			roll(&g.dice)
			list := &e.lists[e.now]
			list.x[i], list.y[i] = f32(g.dice.sx) * 0.75, f32(g.dice.sy) * 0.75
			list.hp[i] = 3
		}
		turn(&g.hero)
		sort_enemies(e)
		now := &e.lists[e.now]
		for i := 0; i < ENEMIES; i += 4 {
			dx, dy := F4(g.hero.x) - load(now.x[:], i), F4(g.hero.y) - load(now.y[:], i)
			far := simd.sqrt(dx * dx + dy * dy)
			crowds: [4]f32
			for square, k in squares(load(now.x[:], i), load(now.y[:], i), 16.002, 3) {
				crowds[k] = f32(count_near(e, now.x[i + k], now.y[i + k], square))
			}
			pace, moves := F4(60) / simd.from_array(crowds), simd.lanes_gt(far, F4(4))
			store(e.vx[:], i, simd.select(moves, dx / far * pace, F4(0)))
			store(e.vy[:], i, simd.select(moves, dy / far * pace, F4(0)))
		}
		for _ in 0 ..< 100 {
			roll(&g.dice)
			push(s, g.hero.x, g.hero.y, f32(g.dice.sx - 2048) * 0.125, f32(g.dice.sy - 1019) * 0.25)
			append(&g.life, 64 + g.dice.sx / 64)
		}
		for i := 0; i < len(g.life); i += 4 {
			x, y: [4]f32
			n := min(4, len(g.life) - i)
			if n == 4 {
				x, y = (^[4]f32)(&s.x[i])^, (^[4]f32)(&s.y[i])^
			} else {
				copy(x[:], s.x[i:])
				copy(y[:], s.y[i:])
			}
			four := squares(simd.from_array(x), simd.from_array(y), 8.001, 2)
			for k in 0 ..< n do hit_near(e, x[k], y[k], four[k], &g.life[i + k])
		}
		age_columns(s, &g.life, &g.dead)
		for i := 0; i < ENEMIES; i += 4 {
			dx, dy := F4(g.hero.x) - load(now.x[:], i), F4(g.hero.y) - load(now.y[:], i)
			near := simd.lanes_lt(dx * dx + dy * dy, F4(144))
			shot := simd.lanes_le(load(now.hp[:], i), F4(0))
			bits := transmute(u8)simd.extract_lsbs(near | shot)
			for ; bits != 0; bits &= bits - 1 do append(&g.dead, i + int(intrinsics.count_trailing_zeros(bits)))
		}
		g.missing = len(g.dead)
		// From the end, so that the enemy that takes the place of a dead one is alive.
		last := ENEMIES
		#reverse for i in g.dead {
			if now.hp[i] <= 0 {
				g.score += 1
				for k in 0 ..< 8 {
					push(&g.sparks, now.x[i], now.y[i], spark(k))
					append(&g.spark_life, 30)
				}
			} else {
				g.hurt += 1
			}
			last -= 1
			for column in ([?]^Room{&now.x, &now.y, &now.hp, &e.vx, &e.vy}) do column[i] = column[last]
		}
		clear(&g.dead)
		age_columns(&g.sparks, &g.spark_life, &g.dead)
		step(&g.hero)
		go(now.x[:last], e.vx[:last])
		go(now.y[:last], e.vy[:last])
		move_columns(s)
		move_columns(&g.sparks)
	})
	e := g.enemies
	now := &e.lists[e.now]
	for i in 0 ..< ENEMIES - g.missing do add(now.x[i], now.y[i], e.vx[i], e.vy[i], now.hp[i])
	add_columns(g.shots)
	add_columns(g.sparks)
	add(f32(g.score), f32(g.hurt))
	return t
}

main :: proc() {
	is_tuned := os.args[2] == "tuned"
	run: proc(frames: int) -> f64
	switch os.args[1] {
	case "chase":
		run = chase_tuned if is_tuned else chase_plain
	case "follow":
		run = follow_tuned if is_tuned else follow_plain
	case "hits":
		run = hits_tuned if is_tuned else hits_plain
	case "spray":
		run = spray_tuned if is_tuned else spray_plain
	case "game":
		run = game_tuned if is_tuned else game_plain
	}
	t := run(120 if os.args[1] == "hits" else 600)
	fmt.printf("%.6f %08x %.3f\n", t, hash, total)
}
