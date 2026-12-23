// The four rules in TypeScript, for Node and Bun. Arguments: <rule> <plain|tuned>.
// See ../README.md for what every version must do. JavaScript counts with 64-bit numbers, so it has no hash to compare.

const DT = 1 / 60, PX = 1536, PY = 764;
const ENEMIES = 10000, SHOTS = 1000;

let sx = 1, sy = 1;
function roll() {
  sx = (sx * 1229 + 1) % 4096;
  sy = (sy * 1013 + 7) % 2039;
}

let total = 0;

function median(frames: number, frame: () => void): number {
  const times: number[] = [];
  for (let i = 0; i < frames; i++) {
    const start = performance.now();
    frame();
    const t = performance.now() - start;
    if (i >= frames / 2) times.push(t);
  }
  times.sort((a, b) => a - b);
  return times[times.length >> 1];
}

// Plain: an object for each enemy, and the rule as a loop.

type Enemy = { x: number; y: number; vx: number; vy: number; speed: number; hp: number; target: Enemy | null };
type Shot = { x: number; y: number; vx: number; vy: number; damage: number; life: number };

function enemies(vy: number): Enemy[] {
  const list: Enemy[] = [];
  for (let i = 0; i < ENEMIES; i++) {
    roll();
    list.push({ x: sx * 0.75, y: sy * 0.75, vx: 0, vy, speed: 30, hp: 100, target: null });
  }
  return list;
}
function move(list: { x: number; y: number; vx: number; vy: number }[]) {
  for (const t of list) {
    t.x += t.vx * DT;
    t.y += t.vy * DT;
  }
}
function walk(e: Enemy, tx: number, ty: number) {
  const dx = tx - e.x, dy = ty - e.y;
  const far = Math.sqrt(dx * dx + dy * dy);
  if (far > 4) {
    e.vx = (dx / far) * e.speed;
    e.vy = (dy / far) * e.speed;
  } else {
    e.vx = 0;
    e.vy = 0;
  }
}
function sum(list: { x: number; y: number; vx: number; vy: number }[]) {
  for (const t of list) total += t.x + t.y + t.vx + t.vy;
}

const plain: Record<string, (frames: number) => number> = {
  chase(frames) {
    const list = enemies(0);
    const t = median(frames, () => {
      for (const e of list) walk(e, PX, PY);
      move(list);
    });
    sum(list);
    return t;
  },
  follow(frames) {
    const list = enemies(0);
    for (const e of list) {
      roll();
      e.target = list[Math.floor((sx * 625) / 256)];
    }
    const t = median(frames, () => {
      for (const e of list) walk(e, e.target!.x, e.target!.y);
      move(list);
    });
    sum(list);
    return t;
  },
  hits(frames) {
    const list = enemies(15);
    const shots: Shot[] = [];
    for (let i = 0; i < SHOTS; i++) {
      roll();
      shots.push({ x: sx * 0.75, y: sy * 0.75, vx: 60, vy: 0, damage: 1, life: 0 });
    }
    const t = median(frames, () => {
      for (const s of shots) {
        for (const e of list) {
          const dx = e.x - s.x, dy = e.y - s.y;
          if (dx * dx + dy * dy < 64) e.hp -= s.damage;
        }
      }
      move(list);
      move(shots);
    });
    for (const e of list) total += e.x + e.y + e.hp;
    return t;
  },
  spray(frames) {
    let shots: Shot[] = [];
    const t = median(frames, () => {
      for (let i = 0; i < 100; i++) {
        roll();
        const vx = (sx - 2048) * 0.125, vy = (sy - 1019) * 0.25;
        shots.push({ x: PX, y: PY, vx, vy, damage: 1, life: 64 + (sx >> 6) });
      }
      shots = shots.filter((s) => --s.life > 0);
      move(shots);
    });
    sum(shots);
    return t;
  },
};

// Tuned: a Float32Array for each field, a grid for the hits, and dead shots swapped with the last one.

function placed(n: number): [Float32Array, Float32Array] {
  const x = new Float32Array(n), y = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    roll();
    x[i] = sx * 0.75;
    y[i] = sy * 0.75;
  }
  return [x, y];
}
function filled(n: number, value: number): Float32Array {
  return new Float32Array(n).fill(value);
}
function go(n: number, x: Float32Array, y: Float32Array, vx: Float32Array, vy: Float32Array) {
  for (let i = 0; i < n; i++) {
    x[i] += vx[i] * DT;
    y[i] += vy[i] * DT;
  }
}
function sums(n: number, ...columns: Float32Array[]) {
  for (const column of columns) for (let i = 0; i < n; i++) total += column[i];
}

const tuned: Record<string, (frames: number) => number> = {
  chase(frames) {
    const [x, y] = placed(ENEMIES);
    const vx = filled(ENEMIES, 0), vy = filled(ENEMIES, 0), speed = filled(ENEMIES, 30);
    const t = median(frames, () => {
      for (let i = 0; i < ENEMIES; i++) {
        const dx = PX - x[i], dy = PY - y[i];
        const far = Math.sqrt(dx * dx + dy * dy);
        if (far > 4) {
          vx[i] = (dx / far) * speed[i];
          vy[i] = (dy / far) * speed[i];
        } else {
          vx[i] = 0;
          vy[i] = 0;
        }
      }
      go(ENEMIES, x, y, vx, vy);
    });
    sums(ENEMIES, x, y, vx, vy);
    return t;
  },
  follow(frames) {
    const [x, y] = placed(ENEMIES);
    const vx = filled(ENEMIES, 0), vy = filled(ENEMIES, 0), speed = filled(ENEMIES, 30);
    const target = new Int32Array(ENEMIES);
    for (let i = 0; i < ENEMIES; i++) {
      roll();
      target[i] = Math.floor((sx * 625) / 256);
    }
    const t = median(frames, () => {
      for (let i = 0; i < ENEMIES; i++) {
        const at = target[i];
        const dx = x[at] - x[i], dy = y[at] - y[i];
        const far = Math.sqrt(dx * dx + dy * dy);
        if (far > 4) {
          vx[i] = (dx / far) * speed[i];
          vy[i] = (dy / far) * speed[i];
        } else {
          vx[i] = 0;
          vy[i] = 0;
        }
      }
      go(ENEMIES, x, y, vx, vy);
    });
    sums(ENEMIES, x, y, vx, vy);
    return t;
  },
  hits(frames) {
    const W = 100, H = 50, SIDE = 1 / 32;
    const [x, y] = placed(ENEMIES);
    const vx = filled(ENEMIES, 0), vy = filled(ENEMIES, 15), hp = filled(ENEMIES, 100);
    const [shotX, shotY] = placed(SHOTS);
    const shotVx = filled(SHOTS, 60), shotVy = filled(SHOTS, 0), damage = filled(SHOTS, 1);
    const start = new Int32Array(W * H + 1), items = new Int32Array(ENEMIES), cell = new Int32Array(ENEMIES);
    const t = median(frames, () => {
      start.fill(0);
      for (let i = 0; i < ENEMIES; i++) {
        const at = ((y[i] * SIDE) | 0) * W + ((x[i] * SIDE) | 0);
        cell[i] = at;
        start[at]++;
      }
      for (let i = 0, n = 0; i <= W * H; i++) {
        n += start[i];
        start[i] = n;
      }
      for (let i = ENEMIES - 1; i >= 0; i--) items[--start[cell[i]]] = i;
      for (let k = 0; k < SHOTS; k++) {
        const px = shotX[k], py = shotY[k];
        const left = Math.max(0, ((px - 8) * SIDE) | 0), right = Math.min(W - 1, ((px + 8) * SIDE) | 0);
        const top = Math.max(0, ((py - 8) * SIDE) | 0), bottom = Math.min(H - 1, ((py + 8) * SIDE) | 0);
        for (let row = top; row <= bottom; row++) {
          const to = start[row * W + right + 1];
          for (let j = start[row * W + left]; j < to; j++) {
            const i = items[j];
            const dx = x[i] - px, dy = y[i] - py;
            if (dx * dx + dy * dy < 64) hp[i] -= damage[k];
          }
        }
      }
      go(ENEMIES, x, y, vx, vy);
      go(SHOTS, shotX, shotY, shotVx, shotVy);
    });
    sums(ENEMIES, x, y, hp);
    return t;
  },
  spray(frames) {
    const ROOM = 20000;
    const x = filled(ROOM, 0), y = filled(ROOM, 0), vx = filled(ROOM, 0), vy = filled(ROOM, 0);
    const life = new Int32Array(ROOM);
    let n = 0;
    const t = median(frames, () => {
      for (let i = 0; i < 100; i++, n++) {
        roll();
        x[n] = PX;
        y[n] = PY;
        vx[n] = (sx - 2048) * 0.125;
        vy[n] = (sy - 1019) * 0.25;
        life[n] = 64 + (sx >> 6);
      }
      for (let i = 0; i < n; ) {
        if (--life[i] > 0) {
          i++;
          continue;
        }
        // The last one comes here and takes its turn next.
        n--;
        x[i] = x[n];
        y[i] = y[n];
        vx[i] = vx[n];
        vy[i] = vy[n];
        life[i] = life[n];
      }
      go(n, x, y, vx, vy);
    });
    sums(n, x, y, vx, vy);
    return t;
  },
};

const [rule, style] = process.argv.slice(2);
const time = (style === "tuned" ? tuned : plain)[rule](rule === "hits" ? 120 : 600);
console.log(`${time.toFixed(6)} - ${total.toFixed(3)}`);
