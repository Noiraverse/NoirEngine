// The four rules in Go. Usage: bench <rule> <plain|tuned>. See ../README.md for what every version must do.
package main

import (
	"fmt"
	"math"
	"os"
	"slices"
	"syscall"
	"unsafe"
)

const (
	DT      float32 = 1.0 / 60.0
	PX      float32 = 1536
	PY      float32 = 764
	ENEMIES         = 10000
	SHOTS           = 1000
)

type Dice struct{ sx, sy int32 }

func (d *Dice) roll() {
	d.sx = (d.sx*1229 + 1) % 4096
	d.sy = (d.sy*1013 + 7) % 2039
}

var hash uint32
var total float64

func add(values ...float32) {
	h := uint32(2166136261)
	for _, v := range values {
		h = (h ^ math.Float32bits(v)) * 16777619
		total += float64(v)
	}
	hash += h
}

// time.Now counts in steps of half a millisecond on Windows, so ask the system for its finer clock.
var counter = syscall.NewLazyDLL("kernel32.dll").NewProc("QueryPerformanceCounter")
var frequency = syscall.NewLazyDLL("kernel32.dll").NewProc("QueryPerformanceFrequency")

func ask(clock *syscall.LazyProc) (n int64) {
	clock.Call(uintptr(unsafe.Pointer(&n)))
	return
}

func median(frames int, frame func()) float64 {
	times := []float64{}
	rate := float64(ask(frequency))
	for i := range frames {
		start := ask(counter)
		frame()
		t := float64(ask(counter)-start) / rate * 1000
		if i >= frames/2 {
			times = append(times, t)
		}
	}
	slices.Sort(times)
	return times[len(times)/2]
}

// Plain: a slice of structs with everything an enemy has, and the rule as a loop.

type Enemy struct {
	x, y, vx, vy, speed, hp float32
	target                  int
}
type Shot struct {
	x, y, vx, vy, damage float32
	life                 int32
}

func enemies(dice *Dice, vy float32) []Enemy {
	list := make([]Enemy, ENEMIES)
	for i := range list {
		dice.roll()
		list[i] = Enemy{x: float32(dice.sx) * 0.75, y: float32(dice.sy) * 0.75, vy: vy, speed: 30, hp: 100}
	}
	return list
}
func moveEnemies(list []Enemy) {
	for i := range list {
		e := &list[i]
		e.x += e.vx * DT
		e.y += e.vy * DT
	}
}
func moveShots(list []Shot) {
	for i := range list {
		s := &list[i]
		s.x += s.vx * DT
		s.y += s.vy * DT
	}
}
func walk(e *Enemy, tx, ty float32) {
	dx, dy := tx-e.x, ty-e.y
	far := float32(math.Sqrt(float64(dx*dx + dy*dy)))
	if far > 4 {
		e.vx = dx / far * e.speed
		e.vy = dy / far * e.speed
	} else {
		e.vx, e.vy = 0, 0
	}
}
func sumEnemies(list []Enemy) {
	for _, e := range list {
		add(e.x, e.y, e.vx, e.vy)
	}
}

func chasePlain(frames int) float64 {
	list := enemies(&Dice{1, 1}, 0)
	t := median(frames, func() {
		for i := range list {
			walk(&list[i], PX, PY)
		}
		moveEnemies(list)
	})
	sumEnemies(list)
	return t
}
func followPlain(frames int) float64 {
	dice := Dice{1, 1}
	list := enemies(&dice, 0)
	for i := range list {
		dice.roll()
		list[i].target = int(dice.sx * 625 / 256)
	}
	t := median(frames, func() {
		for i := range list {
			target := &list[list[i].target]
			walk(&list[i], target.x, target.y)
		}
		moveEnemies(list)
	})
	sumEnemies(list)
	return t
}
func hitsPlain(frames int) float64 {
	dice := Dice{1, 1}
	list := enemies(&dice, 15)
	shots := make([]Shot, SHOTS)
	for i := range shots {
		dice.roll()
		shots[i] = Shot{x: float32(dice.sx) * 0.75, y: float32(dice.sy) * 0.75, vx: 60, damage: 1}
	}
	t := median(frames, func() {
		for k := range shots {
			s := &shots[k]
			for i := range list {
				e := &list[i]
				dx, dy := e.x-s.x, e.y-s.y
				if dx*dx+dy*dy < 64 {
					e.hp -= s.damage
				}
			}
		}
		moveEnemies(list)
		moveShots(shots)
	})
	for _, e := range list {
		add(e.x, e.y, e.hp)
	}
	return t
}
func sprayPlain(frames int) float64 {
	dice := Dice{1, 1}
	shots := []Shot{}
	t := median(frames, func() {
		for range 100 {
			dice.roll()
			vx, vy := float32(dice.sx-2048)*0.125, float32(dice.sy-1019)*0.25
			shots = append(shots, Shot{PX, PY, vx, vy, 1, 64 + dice.sx/64})
		}
		kept := shots[:0]
		for _, s := range shots {
			s.life--
			if s.life > 0 {
				kept = append(kept, s)
			}
		}
		shots = kept
		moveShots(shots)
	})
	for _, s := range shots {
		add(s.x, s.y, s.vx, s.vy)
	}
	return t
}

// Tuned: one slice per field, a grid for the hits, and dead shots swapped with the last one.

type Columns struct{ x, y, vx, vy []float32 }

func (c *Columns) push(x, y, vx, vy float32) {
	c.x, c.y = append(c.x, x), append(c.y, y)
	c.vx, c.vy = append(c.vx, vx), append(c.vy, vy)
}
func (c *Columns) move() {
	n := len(c.x)
	x, y, vx, vy := c.x[:n], c.y[:n], c.vx[:n], c.vy[:n]
	for i := range x {
		x[i] += vx[i] * DT
		y[i] += vy[i] * DT
	}
}
func (c *Columns) sum() {
	for i := range c.x {
		add(c.x[i], c.y[i], c.vx[i], c.vy[i])
	}
}
func columns(dice *Dice, n int, vx, vy float32) *Columns {
	c := &Columns{}
	for range n {
		dice.roll()
		c.push(float32(dice.sx)*0.75, float32(dice.sy)*0.75, vx, vy)
	}
	return c
}
func filled(n int, value float32) []float32 {
	return slices.Repeat([]float32{value}, n)
}
func velocity(dx, dy, speed float32) (float32, float32) {
	far := float32(math.Sqrt(float64(dx*dx + dy*dy)))
	if far > 4 {
		return dx / far * speed, dy / far * speed
	}
	return 0, 0
}

func chaseTuned(frames int) float64 {
	c := columns(&Dice{1, 1}, ENEMIES, 0, 0)
	speed := filled(ENEMIES, 30)
	t := median(frames, func() {
		n := len(c.x)
		x, y, vx, vy, speed := c.x[:n], c.y[:n], c.vx[:n], c.vy[:n], speed[:n]
		for i := range x {
			vx[i], vy[i] = velocity(PX-x[i], PY-y[i], speed[i])
		}
		c.move()
	})
	c.sum()
	return t
}
func followTuned(frames int) float64 {
	dice := Dice{1, 1}
	c := columns(&dice, ENEMIES, 0, 0)
	speed := filled(ENEMIES, 30)
	target := make([]int32, ENEMIES)
	for i := range target {
		dice.roll()
		target[i] = dice.sx * 625 / 256
	}
	t := median(frames, func() {
		n := len(c.x)
		x, y, vx, vy, speed, target := c.x[:n], c.y[:n], c.vx[:n], c.vy[:n], speed[:n], target[:n]
		for i := range x {
			at := target[i]
			vx[i], vy[i] = velocity(x[at]-x[i], y[at]-y[i], speed[i])
		}
		c.move()
	})
	c.sum()
	return t
}
func hitsTuned(frames int) float64 {
	const W, H = 100, 50
	const SIDE float32 = 1.0 / 32
	dice := Dice{1, 1}
	c := columns(&dice, ENEMIES, 0, 15)
	hp := filled(ENEMIES, 100)
	s := columns(&dice, SHOTS, 60, 0)
	damage := filled(SHOTS, 1)
	start, items, cell := make([]int32, W*H+1), make([]int32, ENEMIES), make([]int32, ENEMIES)
	t := median(frames, func() {
		clear(start)
		for i := range cell {
			at := int32(c.y[i]*SIDE)*W + int32(c.x[i]*SIDE)
			cell[i] = at
			start[at]++
		}
		n := int32(0)
		for i := range start {
			n += start[i]
			start[i] = n
		}
		for i := ENEMIES - 1; i >= 0; i-- {
			start[cell[i]]--
			items[start[cell[i]]] = int32(i)
		}
		for k := range SHOTS {
			x, y := s.x[k], s.y[k]
			left, right := max(0, int32((x-8)*SIDE)), min(W-1, int32((x+8)*SIDE))
			top, bottom := max(0, int32((y-8)*SIDE)), min(H-1, int32((y+8)*SIDE))
			for row := top; row <= bottom; row++ {
				for _, i := range items[start[row*W+left]:start[row*W+right+1]] {
					dx, dy := c.x[i]-x, c.y[i]-y
					if dx*dx+dy*dy < 64 {
						hp[i] -= damage[k]
					}
				}
			}
		}
		c.move()
		s.move()
	})
	for i := range hp {
		add(c.x[i], c.y[i], hp[i])
	}
	return t
}
func sprayTuned(frames int) float64 {
	dice := Dice{1, 1}
	c := &Columns{}
	life := []int32{}
	t := median(frames, func() {
		for range 100 {
			dice.roll()
			c.push(PX, PY, float32(dice.sx-2048)*0.125, float32(dice.sy-1019)*0.25)
			life = append(life, 64+dice.sx/64)
		}
		for i := 0; i < len(life); {
			life[i]--
			if life[i] > 0 {
				i++
				continue
			}
			// The last one comes here and takes its turn next.
			last := len(life) - 1
			c.x[i], c.y[i], c.vx[i], c.vy[i], life[i] = c.x[last], c.y[last], c.vx[last], c.vy[last], life[last]
			c.x, c.y, c.vx, c.vy, life = c.x[:last], c.y[:last], c.vx[:last], c.vy[:last], life[:last]
		}
		c.move()
	})
	c.sum()
	return t
}

func main() {
	rules := map[string]func(int) float64{
		"chase plain": chasePlain, "chase tuned": chaseTuned,
		"follow plain": followPlain, "follow tuned": followTuned,
		"hits plain": hitsPlain, "hits tuned": hitsTuned,
		"spray plain": sprayPlain, "spray tuned": sprayTuned,
	}
	frames := 600
	if os.Args[1] == "hits" {
		frames = 120
	}
	t := rules[os.Args[1]+" "+os.Args[2]](frames)
	fmt.Printf("%.6f %08x %.3f\n", t, hash, total)
}
