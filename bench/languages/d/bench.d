// The four rules in D. Usage: bench <rule> <plain|tuned>. See ../README.md for what every version must do.
import core.simd;
import core.time : MonoTime;
import ldc.intrinsics : llvm_sqrt;
import ldc.simd : loadUnaligned, storeUnaligned, mask = greaterMask;
import std.algorithm : max, min, remove, sort, SwapStrategy;
import std.math : sqrt;
import std.stdio : writefln;

enum float DT = 1.0f / 60.0f;
enum float PX = 1536, PY = 764;
enum ENEMIES = 10_000, SHOTS = 1_000;

int sx = 1, sy = 1;
void roll() {
    sx = (sx * 1229 + 1) % 4096;
    sy = (sy * 1013 + 7) % 2039;
}

uint hash;
double total = 0;
void add(const float[] values...) {
    uint h = 2_166_136_261;
    foreach (v; values) {
        h = (h ^ *cast(uint*)&v) * 16_777_619;
        total += v;
    }
    hash += h;
}

double median(alias frame)(int frames) {
    double[] times;
    foreach (i; 0 .. frames) {
        auto start = MonoTime.currTime;
        frame();
        auto t = (MonoTime.currTime - start).total!"nsecs" / 1e6;
        if (i >= frames / 2) times ~= t;
    }
    times.sort();
    return times[$ / 2];
}

// Plain: a list of structs with everything an enemy has, and the rule as a loop.

struct Enemy { float x, y, vx = 0, vy = 0, speed = 30, hp = 100; int target; }
struct Shot { float x, y, vx, vy, damage = 1; int life; }

Enemy[] place(float vy) {
    Enemy[] list;
    foreach (i; 0 .. ENEMIES) {
        roll();
        list ~= Enemy(sx * 0.75f, sy * 0.75f, 0, vy);
    }
    return list;
}
void move(T)(T[] things) {
    foreach (ref t; things) {
        t.x += t.vx * DT;
        t.y += t.vy * DT;
    }
}
void walk(ref Enemy e, float tx, float ty) {
    float dx = tx - e.x, dy = ty - e.y;
    float far = sqrt(dx * dx + dy * dy);
    if (far > 4) {
        e.vx = dx / far * e.speed;
        e.vy = dy / far * e.speed;
    } else {
        e.vx = e.vy = 0;
    }
}
void addAll(T)(T[] things) {
    foreach (ref t; things) add(t.x, t.y, t.vx, t.vy);
}

double chasePlain() {
    auto list = place(0);
    auto t = median!({
        foreach (ref e; list) walk(e, PX, PY);
        move(list);
    })(600);
    addAll(list);
    return t;
}
double followPlain() {
    auto list = place(0);
    foreach (ref e; list) {
        roll();
        e.target = sx * 625 / 256;
    }
    auto t = median!({
        foreach (ref e; list) walk(e, list[e.target].x, list[e.target].y);
        move(list);
    })(600);
    addAll(list);
    return t;
}
double hitsPlain() {
    auto list = place(15);
    Shot[] shots;
    foreach (i; 0 .. SHOTS) {
        roll();
        shots ~= Shot(sx * 0.75f, sy * 0.75f, 60, 0);
    }
    auto t = median!({
        foreach (ref s; shots)
            foreach (ref e; list) {
                float dx = e.x - s.x, dy = e.y - s.y;
                if (dx * dx + dy * dy < 64) e.hp -= s.damage;
            }
        move(list);
        move(shots);
    })(120);
    foreach (ref e; list) add(e.x, e.y, e.hp);
    return t;
}
double sprayPlain() {
    Shot[] shots;
    auto t = median!({
        foreach (i; 0 .. 100) {
            roll();
            shots ~= Shot(PX, PY, (sx - 2048) * 0.125f, (sy - 1019) * 0.25f, 1, 64 + sx / 64);
        }
        size_t kept;
        foreach (s; shots) {
            if (--s.life <= 0) continue;
            shots[kept++] = s;
        }
        // Nothing else looks at this list, so it can grow in place again.
        shots.length = kept;
        shots.assumeSafeAppend();
        move(shots);
    })(600);
    addAll(shots);
    return t;
}

// Tuned: one list per field, four at a time with float4, a grid for the hits, and dead shots swapped with the last one.

struct Columns {
    float[] x, y, vx, vy;
    // How many are in use, because the lists only ever grow.
    size_t n;

    void push(float px, float py, float pvx, float pvy) {
        if (n == x.length)
            foreach (column; [&x, &y, &vx, &vy]) (*column).length = max(16, n * 2);
        x[n] = px;
        y[n] = py;
        vx[n] = pvx;
        vy[n++] = pvy;
    }
    void drop(size_t i) {
        n--;
        x[i] = x[n];
        y[i] = y[n];
        vx[i] = vx[n];
        vy[i] = vy[n];
    }
    void move() {
        go(x[0 .. n], vx[0 .. n]);
        go(y[0 .. n], vy[0 .. n]);
    }
    static void go(float[] at, const float[] v) {
        size_t i;
        for (; i + 4 <= at.length; i += 4)
            storeUnaligned!float4(load(at, i) + load(v, i) * cast(float4) DT, &at[i]);
        for (; i < at.length; i++) at[i] += v[i] * DT;
    }
    void sum() {
        foreach (i; 0 .. n) add(x[i], y[i], vx[i], vy[i]);
    }
}
float4 load(const float[] column, size_t i) {
    pragma(inline, true);
    return loadUnaligned!float4(&column[i]);
}
Columns columns(int count, float vx, float vy) {
    Columns c;
    foreach (i; 0 .. count) {
        roll();
        c.push(sx * 0.75f, sy * 0.75f, vx, vy);
    }
    return c;
}
float[] filled(size_t count, float value) {
    auto column = new float[count];
    column[] = value;
    return column;
}
// ENEMIES is a multiple of four, so there are no leftovers.
void walk4(ref Columns c, const float[] speed, size_t i, float4 tx, float4 ty) {
    pragma(inline, true);
    float4 dx = tx - load(c.x, i), dy = ty - load(c.y, i);
    float4 far = llvm_sqrt(dx * dx + dy * dy), s = load(speed, i);
    auto moves = cast(int4) mask!float4(far, cast(float4) 4.0f);
    storeUnaligned!float4(cast(float4)(cast(int4)(dx / far * s) & moves), &c.vx[i]);
    storeUnaligned!float4(cast(float4)(cast(int4)(dy / far * s) & moves), &c.vy[i]);
}

double chaseTuned() {
    auto c = columns(ENEMIES, 0, 0);
    auto speed = filled(ENEMIES, 30);
    auto t = median!({
        for (size_t i; i < ENEMIES; i += 4) walk4(c, speed, i, cast(float4) PX, cast(float4) PY);
        c.move();
    })(600);
    c.sum();
    return t;
}
double followTuned() {
    auto c = columns(ENEMIES, 0, 0);
    auto speed = filled(ENEMIES, 30);
    int[] target;
    foreach (i; 0 .. ENEMIES) {
        roll();
        target ~= sx * 625 / 256;
    }
    auto t = median!({
        for (size_t i; i < ENEMIES; i += 4) {
            float4 x, y;
            static foreach (k; 0 .. 4) {
                x[k] = c.x[target[i + k]];
                y[k] = c.y[target[i + k]];
            }
            walk4(c, speed, i, x, y);
        }
        c.move();
    })(600);
    c.sum();
    return t;
}
double hitsTuned() {
    enum W = 100, H = 50;
    enum float SIDE = 1.0f / 32;
    auto c = columns(ENEMIES, 0, 15);
    auto hp = filled(ENEMIES, 100);
    auto s = columns(SHOTS, 60, 0);
    auto damage = filled(SHOTS, 1);
    auto start = new int[W * H + 1], items = new int[ENEMIES], cell = new int[ENEMIES];
    auto t = median!({
        start[] = 0;
        foreach (i, ref at; cell) {
            at = cast(int)(c.y[i] * SIDE) * W + cast(int)(c.x[i] * SIDE);
            start[at]++;
        }
        int n;
        foreach (ref first; start) first = n += first;
        foreach_reverse (i, at; cell) items[--start[at]] = cast(int) i;
        foreach (k; 0 .. SHOTS) {
            float x = s.x[k], y = s.y[k];
            int left = max(0, cast(int)((x - 8) * SIDE)), right = min(W - 1, cast(int)((x + 8) * SIDE));
            int top = max(0, cast(int)((y - 8) * SIDE)), bottom = min(H - 1, cast(int)((y + 8) * SIDE));
            foreach (row; top .. bottom + 1)
                foreach (i; items[start[row * W + left] .. start[row * W + right + 1]]) {
                    float dx = c.x[i] - x, dy = c.y[i] - y;
                    if (dx * dx + dy * dy < 64) hp[i] -= damage[k];
                }
        }
        c.move();
        s.move();
    })(120);
    foreach (i; 0 .. ENEMIES) add(c.x[i], c.y[i], hp[i]);
    return t;
}
double sprayTuned() {
    Columns c;
    int[] life;
    auto t = median!({
        foreach (i; 0 .. 100) {
            roll();
            c.push(PX, PY, (sx - 2048) * 0.125f, (sy - 1019) * 0.25f);
            if (life.length < c.x.length) life.length = c.x.length;
            life[c.n - 1] = 64 + sx / 64;
        }
        for (size_t i; i < c.n;) {
            if (--life[i] > 0) {
                i++;
                continue;
            }
            // The last one comes here and takes its turn next.
            c.drop(i);
            life[i] = life[c.n];
        }
        c.move();
    })(600);
    c.sum();
    return t;
}

int main(string[] args) {
    bool tuned = args[2] == "tuned";
    double t;
    switch (args[1]) {
        case "chase": t = tuned ? chaseTuned() : chasePlain(); break;
        case "follow": t = tuned ? followTuned() : followPlain(); break;
        case "hits": t = tuned ? hitsTuned() : hitsPlain(); break;
        case "spray": t = tuned ? sprayTuned() : sprayPlain(); break;
        default: return 2;
    }
    writefln("%.6f %08x %.3f", t, hash, total);
    return 0;
}
