# The four rules in GDScript. Run: godot --headless --script bench.gd -- <rule> <plain|tuned>
# See ../README.md for what every version must do. GDScript counts with 64-bit numbers, so it has no hash to compare.
extends SceneTree

const DT := 1.0 / 60.0
const PX := 1536.0
const PY := 764.0
const ENEMIES := 10000
const SHOTS := 1000

var sx := 1
var sy := 1
var total := 0.0

func _init() -> void:
	var args := OS.get_cmdline_user_args()
	var frames := 120 if args[0] == "hits" else 600
	var time: float = call(args[0] + "_" + args[1], frames)
	print("%.6f - %.3f" % [time, total])
	quit()

func roll() -> void:
	sx = (sx * 1229 + 1) % 4096
	sy = (sy * 1013 + 7) % 2039

func median(frames: int, frame: Callable) -> float:
	var times: Array[float] = []
	for i in frames:
		var start := Time.get_ticks_usec()
		frame.call()
		var t := (Time.get_ticks_usec() - start) / 1000.0
		if i >= frames / 2:
			times.append(t)
	times.sort()
	return times[times.size() / 2]

# Plain: an object for each enemy, and the rule as a loop.

class Thing:
	var x := 0.0
	var y := 0.0
	var vx := 0.0
	var vy := 0.0

class Enemy extends Thing:
	var speed := 30.0
	var hp := 100.0
	var target := 0

class Shot extends Thing:
	var damage := 1.0
	var life := 0

func enemies(vy: float) -> Array[Enemy]:
	var list: Array[Enemy] = []
	for i in ENEMIES:
		roll()
		var e := Enemy.new()
		e.x = sx * 0.75
		e.y = sy * 0.75
		e.vy = vy
		list.append(e)
	return list

func move_enemies(list: Array[Enemy]) -> void:
	for e in list:
		e.x += e.vx * DT
		e.y += e.vy * DT

func move_shots(list: Array[Shot]) -> void:
	for s in list:
		s.x += s.vx * DT
		s.y += s.vy * DT

func walk(e: Enemy, tx: float, ty: float) -> void:
	var dx := tx - e.x
	var dy := ty - e.y
	var far := sqrt(dx * dx + dy * dy)
	if far > 4.0:
		e.vx = dx / far * e.speed
		e.vy = dy / far * e.speed
	else:
		e.vx = 0.0
		e.vy = 0.0

func chase_plain(frames: int) -> float:
	var list := enemies(0.0)
	var time := median(frames, func() -> void:
		for e in list:
			walk(e, PX, PY)
		move_enemies(list))
	for e in list:
		total += e.x + e.y + e.vx + e.vy
	return time

func follow_plain(frames: int) -> float:
	var list := enemies(0.0)
	for e in list:
		roll()
		e.target = sx * 625 / 256
	var time := median(frames, func() -> void:
		for e in list:
			var target := list[e.target]
			walk(e, target.x, target.y)
		move_enemies(list))
	for e in list:
		total += e.x + e.y + e.vx + e.vy
	return time

func hits_plain(frames: int) -> float:
	var list := enemies(15.0)
	var shots: Array[Shot] = []
	for i in SHOTS:
		roll()
		var s := Shot.new()
		s.x = sx * 0.75
		s.y = sy * 0.75
		s.vx = 60.0
		shots.append(s)
	var time := median(frames, func() -> void:
		for s in shots:
			var x := s.x
			var y := s.y
			for e in list:
				var dx := e.x - x
				var dy := e.y - y
				if dx * dx + dy * dy < 64.0:
					e.hp -= s.damage
		move_enemies(list)
		move_shots(shots))
	for e in list:
		total += e.x + e.y + e.hp
	return time

func spray_plain(frames: int) -> float:
	# In an array of one, because a function inside another can't give an outer name a new list.
	var held: Array = [[] as Array[Shot]]
	var time := median(frames, func() -> void:
		var shots: Array[Shot] = held[0]
		for i in 100:
			roll()
			var s := Shot.new()
			s.x = PX
			s.y = PY
			s.vx = (sx - 2048) * 0.125
			s.vy = (sy - 1019) * 0.25
			s.life = 64 + sx / 64
			shots.append(s)
		var kept: Array[Shot] = []
		for s in shots:
			s.life -= 1
			if s.life > 0:
				kept.append(s)
		move_shots(kept)
		held[0] = kept)
	for s: Shot in held[0]:
		total += s.x + s.y + s.vx + s.vy
	return time

# Tuned: a packed array for each field, in the class itself, which is where GDScript changes them without a copy.
# A grid for the hits, and dead shots swapped with the last one.

var x: PackedFloat32Array
var y: PackedFloat32Array
var vx: PackedFloat32Array
var vy: PackedFloat32Array
var speed: PackedFloat32Array
var hp: PackedFloat32Array
var target: PackedInt32Array
var life: PackedInt32Array
var shot_x: PackedFloat32Array
var shot_y: PackedFloat32Array
var start: PackedInt32Array
var items: PackedInt32Array
var cell: PackedInt32Array
var count := 0

func place_enemies(speed_y: float) -> void:
	count = ENEMIES
	x.resize(count)
	y.resize(count)
	vx.resize(count)
	vy.resize(count)
	speed.resize(count)
	hp.resize(count)
	vy.fill(speed_y)
	speed.fill(30.0)
	hp.fill(100.0)
	for i in count:
		roll()
		x[i] = sx * 0.75
		y[i] = sy * 0.75

func go() -> void:
	for i in count:
		x[i] += vx[i] * DT
		y[i] += vy[i] * DT

func sums() -> void:
	for i in count:
		total += x[i] + y[i] + vx[i] + vy[i]

func chase_tuned(frames: int) -> float:
	place_enemies(0.0)
	var time := median(frames, func() -> void:
		for i in count:
			var dx := PX - x[i]
			var dy := PY - y[i]
			var far := sqrt(dx * dx + dy * dy)
			if far > 4.0:
				vx[i] = dx / far * speed[i]
				vy[i] = dy / far * speed[i]
			else:
				vx[i] = 0.0
				vy[i] = 0.0
		go())
	sums()
	return time

func follow_tuned(frames: int) -> float:
	place_enemies(0.0)
	target.resize(count)
	for i in count:
		roll()
		target[i] = sx * 625 / 256
	var time := median(frames, func() -> void:
		for i in count:
			var at := target[i]
			var dx := x[at] - x[i]
			var dy := y[at] - y[i]
			var far := sqrt(dx * dx + dy * dy)
			if far > 4.0:
				vx[i] = dx / far * speed[i]
				vy[i] = dy / far * speed[i]
			else:
				vx[i] = 0.0
				vy[i] = 0.0
		go())
	sums()
	return time

func hits_tuned(frames: int) -> float:
	const W := 100
	const H := 50
	const SIDE := 1.0 / 32.0
	place_enemies(15.0)
	shot_x.resize(SHOTS)
	shot_y.resize(SHOTS)
	for i in SHOTS:
		roll()
		shot_x[i] = sx * 0.75
		shot_y[i] = sy * 0.75
	start.resize(W * H + 1)
	items.resize(count)
	cell.resize(count)
	var time := median(frames, func() -> void:
		start.fill(0)
		for i in count:
			var at := int(y[i] * SIDE) * W + int(x[i] * SIDE)
			cell[i] = at
			start[at] += 1
		var n := 0
		for i in W * H + 1:
			n += start[i]
			start[i] = n
		for i in range(count - 1, -1, -1):
			var first := start[cell[i]] - 1
			start[cell[i]] = first
			items[first] = i
		for k in SHOTS:
			var px := shot_x[k]
			var py := shot_y[k]
			var left := maxi(0, int((px - 8.0) * SIDE))
			var right := mini(W - 1, int((px + 8.0) * SIDE))
			for row in range(maxi(0, int((py - 8.0) * SIDE)), mini(H - 1, int((py + 8.0) * SIDE)) + 1):
				for j in range(start[row * W + left], start[row * W + right + 1]):
					var i := items[j]
					var dx := x[i] - px
					var dy := y[i] - py
					if dx * dx + dy * dy < 64.0:
						hp[i] -= 1.0
		go()
		for k in SHOTS:
			shot_x[k] += 60.0 * DT)
	for i in count:
		total += x[i] + y[i] + hp[i]
	return time

func spray_tuned(frames: int) -> float:
	const ROOM := 20000
	x.resize(ROOM)
	y.resize(ROOM)
	vx.resize(ROOM)
	vy.resize(ROOM)
	life.resize(ROOM)
	var time := median(frames, func() -> void:
		for i in 100:
			roll()
			x[count] = PX
			y[count] = PY
			vx[count] = (sx - 2048) * 0.125
			vy[count] = (sy - 1019) * 0.25
			life[count] = 64 + sx / 64
			count += 1
		var i := 0
		while i < count:
			life[i] -= 1
			if life[i] > 0:
				i += 1
				continue
			# The last one comes here and takes its turn next.
			count -= 1
			x[i] = x[count]
			y[i] = y[count]
			vx[i] = vx[count]
			vy[i] = vy[count]
			life[i] = life[count]
		go())
	sums()
	return time
