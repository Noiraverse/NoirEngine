// The four rules and the game in C. Usage: bench <rule> <plain|tuned>. See ../README.md for what every version must do.
#include <immintrin.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define DT (1.0f / 60.0f)
#define PX 1536.0f
#define PY 764.0f
#define ENEMIES 10000
#define SHOTS 1000

// A list that grows, with room for reading eight at its end. The benchmark ends when a push finds no memory.
#define List(T) struct { T* at; int n, room; }
#define push(list, ...) do { \
    if ((list)->n == (list)->room) { \
        (list)->room = (list)->room ? (list)->room * 2 : 16; \
        (list)->at = realloc((list)->at, ((list)->room + 8) * sizeof *(list)->at); \
        if (!(list)->at) abort(); \
    } \
    (list)->at[(list)->n++] = __VA_ARGS__; \
} while (0)
#define drop(list, i) ((list)->at[i] = (list)->at[--(list)->n])

static int sx = 1, sy = 1;
static void roll(void) { sx = (sx * 1229 + 1) % 4096; sy = (sy * 1013 + 7) % 2039; }

static uint32_t hash;
static double total;
static void add(int n, const float* values) {
    uint32_t h = 2166136261u;
    for (int i = 0; i < n; i++) {
        uint32_t bits;
        memcpy(&bits, &values[i], 4);
        h = (h ^ bits) * 16777619u;
        total += values[i];
    }
    hash += h;
}
#define ADD(...) add(sizeof((float[]){__VA_ARGS__}) / 4, (float[]){__VA_ARGS__})

static int compare(const void* a, const void* b) {
    double x = *(const double*)a, y = *(const double*)b;
    return (x > y) - (x < y);
}
#ifdef _WIN32
#include <windows.h>
static double now(void) {
    LARGE_INTEGER count, second;
    QueryPerformanceCounter(&count);
    QueryPerformanceFrequency(&second);
    return count.QuadPart * 1000.0 / second.QuadPart;
}
#else
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000.0 + t.tv_nsec / 1e6;
}
#endif
// Always inlined, so that each rule gets a loop of its own.
static inline __attribute__((always_inline)) double median(int frames, void (*frame)(void)) {
    double times[600];
    int n = 0;
    for (int i = 0; i < frames; i++) {
        double start = now();
        frame();
        double t = now() - start;
        if (i >= frames / 2) times[n++] = t;
    }
    qsort(times, n, sizeof *times, compare);
    return times[n / 2];
}

// Plain: a list of structs with everything an enemy has, and the rule as a loop.

typedef struct { float x, y, vx, vy, speed, hp; int target; } Enemy;
typedef struct { float x, y, vx, vy, damage; int life; } Shot;
typedef List(Shot) Shots;

static List(Enemy) enemies;
static Shots shots, sparks;

static void place(float vy) {
    for (int i = 0; i < ENEMIES; i++) { roll(); push(&enemies, (Enemy){sx * 0.75f, sy * 0.75f, 0, vy, 30, 100, 0}); }
}
#define MOVE(list) for (int i = 0; i < (list).n; i++) { \
    (list).at[i].x += (list).at[i].vx * DT; \
    (list).at[i].y += (list).at[i].vy * DT; \
}
#define ADD_ALL(list) for (int i = 0; i < (list).n; i++) ADD((list).at[i].x, (list).at[i].y, (list).at[i].vx, (list).at[i].vy)

static void walk(Enemy* e, float tx, float ty) {
    float dx = tx - e->x, dy = ty - e->y;
    float far_ = sqrtf(dx * dx + dy * dy);
    if (far_ > 4) {
        e->vx = dx / far_ * e->speed;
        e->vy = dy / far_ * e->speed;
    } else {
        e->vx = e->vy = 0;
    }
}
static void chase_frame(void) {
    for (int i = 0; i < enemies.n; i++) walk(&enemies.at[i], PX, PY);
    MOVE(enemies);
}
static double chase_plain(void) {
    place(0);
    double t = median(600, chase_frame);
    ADD_ALL(enemies);
    return t;
}
static void follow_frame(void) {
    for (int i = 0; i < enemies.n; i++) {
        Enemy* e = &enemies.at[i];
        walk(e, enemies.at[e->target].x, enemies.at[e->target].y);
    }
    MOVE(enemies);
}
static double follow_plain(void) {
    place(0);
    for (int i = 0; i < ENEMIES; i++) { roll(); enemies.at[i].target = sx * 625 / 256; }
    double t = median(600, follow_frame);
    ADD_ALL(enemies);
    return t;
}
static void hits_frame(void) {
    for (int k = 0; k < shots.n; k++) {
        Shot s = shots.at[k];
        for (int i = 0; i < enemies.n; i++) {
            float dx = enemies.at[i].x - s.x, dy = enemies.at[i].y - s.y;
            if (dx * dx + dy * dy < 64) enemies.at[i].hp -= s.damage;
        }
    }
    MOVE(enemies);
    MOVE(shots);
}
static double hits_plain(void) {
    place(15);
    for (int i = 0; i < SHOTS; i++) { roll(); push(&shots, (Shot){sx * 0.75f, sy * 0.75f, 60, 0, 1, 0}); }
    double t = median(120, hits_frame);
    for (int i = 0; i < ENEMIES; i++) ADD(enemies.at[i].x, enemies.at[i].y, enemies.at[i].hp);
    return t;
}
static void fire(float x, float y) {
    for (int i = 0; i < 100; i++) {
        roll();
        push(&shots, (Shot){x, y, (sx - 2048) * 0.125f, (sy - 1019) * 0.25f, 1, 64 + sx / 64});
    }
}
static void age(Shots* list) {
    int kept = 0;
    for (int i = 0; i < list->n; i++) {
        Shot s = list->at[i];
        if (--s.life > 0) list->at[kept++] = s;
    }
    list->n = kept;
}
static void spray_frame(void) {
    fire(PX, PY);
    age(&shots);
    MOVE(shots);
}
static double spray_plain(void) {
    double t = median(600, spray_frame);
    ADD_ALL(shots);
    return t;
}

// Tuned: one list per field, four at a time with SSE2, a grid for the hits, and dead shots swapped with the last one.

typedef List(float) Column;
typedef List(int) Numbers;
typedef struct { Column x, y, vx, vy; } Columns;

static Columns e, s;
static Column speed, hp, damage;
static Numbers target, life;

static void push4(Columns* c, float x, float y, float vx, float vy) {
    push(&c->x, x);
    push(&c->y, y);
    push(&c->vx, vx);
    push(&c->vy, vy);
}
static void drop4(Columns* c, int i) {
    drop(&c->x, i);
    drop(&c->y, i);
    drop(&c->vx, i);
    drop(&c->vy, i);
}
static void move4(Columns* c) {
    float *restrict x = c->x.at, *restrict y = c->y.at, *restrict vx = c->vx.at, *restrict vy = c->vy.at;
    __m128 dt = _mm_set1_ps(DT);
    int i = 0;
    for (; i + 4 <= c->x.n; i += 4) {
        _mm_storeu_ps(&x[i], _mm_add_ps(_mm_loadu_ps(&x[i]), _mm_mul_ps(_mm_loadu_ps(&vx[i]), dt)));
        _mm_storeu_ps(&y[i], _mm_add_ps(_mm_loadu_ps(&y[i]), _mm_mul_ps(_mm_loadu_ps(&vy[i]), dt)));
    }
    for (; i < c->x.n; i++) { x[i] += vx[i] * DT; y[i] += vy[i] * DT; }
}
// ENEMIES is a multiple of four, so there are no leftovers.
static inline void walk4(const float* pace, int i, __m128 tx, __m128 ty) {
    __m128 dx = _mm_sub_ps(tx, _mm_loadu_ps(&e.x.at[i])), dy = _mm_sub_ps(ty, _mm_loadu_ps(&e.y.at[i]));
    __m128 far_ = _mm_sqrt_ps(_mm_add_ps(_mm_mul_ps(dx, dx), _mm_mul_ps(dy, dy)));
    __m128 moves = _mm_cmpgt_ps(far_, _mm_set1_ps(4)), v = _mm_loadu_ps(&pace[i]);
    _mm_storeu_ps(&e.vx.at[i], _mm_and_ps(moves, _mm_mul_ps(_mm_div_ps(dx, far_), v)));
    _mm_storeu_ps(&e.vy.at[i], _mm_and_ps(moves, _mm_mul_ps(_mm_div_ps(dy, far_), v)));
}
static void place4(float vy) {
    for (int i = 0; i < ENEMIES; i++) { roll(); push4(&e, sx * 0.75f, sy * 0.75f, 0, vy); push(&speed, 30); push(&hp, 100); }
}
static void add4(const Columns* c) {
    for (int i = 0; i < c->x.n; i++) ADD(c->x.at[i], c->y.at[i], c->vx.at[i], c->vy.at[i]);
}

static void chase_frame4(void) {
    __m128 px = _mm_set1_ps(PX), py = _mm_set1_ps(PY);
    for (int i = 0; i < ENEMIES; i += 4) walk4(speed.at, i, px, py);
    move4(&e);
}
static double chase_tuned(void) {
    place4(0);
    double t = median(600, chase_frame4);
    add4(&e);
    return t;
}
static void follow_frame4(void) {
    const float *x = e.x.at, *y = e.y.at;
    for (int i = 0; i < ENEMIES; i += 4) {
        const int* at = &target.at[i];
        walk4(speed.at, i, _mm_setr_ps(x[at[0]], x[at[1]], x[at[2]], x[at[3]]), _mm_setr_ps(y[at[0]], y[at[1]], y[at[2]], y[at[3]]));
    }
    move4(&e);
}
static double follow_tuned(void) {
    place4(0);
    for (int i = 0; i < ENEMIES; i++) { roll(); push(&target, sx * 625 / 256); }
    double t = median(600, follow_frame4);
    add4(&e);
    return t;
}

#define W 96
#define H 49
#define SIDE (1.0f / 32)
static int start[W * H + 1], items[ENEMIES], cell[ENEMIES];

static int most(int a, int b) { return a > b ? a : b; }
static int least(int a, int b) { return a < b ? a : b; }
static void build(void) {
    memset(start, 0, sizeof start);
    for (int i = 0; i < ENEMIES; i++) start[cell[i] = (int)(e.y.at[i] * SIDE) * W + (int)(e.x.at[i] * SIDE)]++;
    for (int i = 0, n = 0; i <= W * H; i++) start[i] = n += start[i];
    for (int i = ENEMIES; i-- > 0;) {
        int at = --start[cell[i]];
        items[at] = i;
    }
}
static void hits_frame4(void) {
    build();
    // One at a time, because so few enemies are around a shot that four at once are slower.
    for (int k = 0; k < SHOTS; k++) {
        float x = s.x.at[k], y = s.y.at[k];
        int left = most(0, (int)((x - 8) * SIDE)), right = least(W, (int)((x + 8) * SIDE) + 1);
        int top = most(0, (int)((y - 8) * SIDE)), bottom = least(H, (int)((y + 8) * SIDE) + 1);
        for (int row = top; left < right && row < bottom; row++)
            for (int at = start[row * W + left]; at < start[row * W + right]; at++) {
                int i = items[at];
                float dx = e.x.at[i] - x, dy = e.y.at[i] - y;
                if (dx * dx + dy * dy < 64) hp.at[i] -= damage.at[k];
            }
    }
    move4(&e);
    move4(&s);
}
static double hits_tuned(void) {
    place4(15);
    for (int i = 0; i < SHOTS; i++) { roll(); push4(&s, sx * 0.75f, sy * 0.75f, 60, 0); push(&damage, 1); }
    double t = median(120, hits_frame4);
    for (int i = 0; i < ENEMIES; i++) ADD(e.x.at[i], e.y.at[i], hp.at[i]);
    return t;
}
static void fire4(float x, float y) {
    for (int i = 0; i < 100; i++) {
        roll();
        push4(&s, x, y, (sx - 2048) * 0.125f, (sy - 1019) * 0.25f);
        push(&life, 64 + sx / 64);
    }
}
static void age4(Columns* c, Numbers* life) {
    for (int i = 0; i < life->n;) {
        if (--life->at[i] > 0) { i++; continue; }
        // The last one comes here and takes its turn next.
        drop4(c, i);
        drop(life, i);
    }
}
static void spray_frame4(void) {
    fire4(PX, PY);
    age4(&s, &life);
    move4(&s);
}
static double spray_tuned(void) {
    double t = median(600, spray_frame4);
    add4(&s);
    return t;
}

// The whole game: 10,000 enemies hunt a player who fires 100 shots a frame. See `game` in the README.

static struct { float x, y, vx, vy; } hero = {PX, PY, 90, 60};
static int missing = ENEMIES, score, hurt;
static Numbers grid[W * H];

static void turn(void) {
    if (hero.x > 2400) hero.vx = -90;
    if (hero.x < 600) hero.vx = 90;
    if (hero.y > 1100) hero.vy = -60;
    if (hero.y < 400) hero.vy = 60;
}
static void go(void) { hero.x += hero.vx * DT; hero.y += hero.vy * DT; }

// Runs its last argument for each enemy in the cells around a place, as `other`.
#define AROUND(px, py, within, ...) do { \
    int left = most(0, (int)((px - within) * SIDE)), right = least(W, (int)((px + within) * SIDE) + 1); \
    int top = most(0, (int)((py - within) * SIDE)), bottom = least(H, (int)((py + within) * SIDE) + 1); \
    for (int row = top; row < bottom; row++) \
        for (int column = left; column < right; column++) \
            for (int k = 0; k < grid[row * W + column].n; k++) { \
                Enemy* other = &enemies.at[grid[row * W + column].at[k]]; \
                float dx = other->x - px, dy = other->y - py; \
                if (dx * dx + dy * dy < within * within) { __VA_ARGS__ } \
            } \
} while (0)

static void game_frame(void) {
    for (int i = 0; i < missing; i++) { roll(); push(&enemies, (Enemy){sx * 0.75f, sy * 0.75f, 0, 0, 60, 3, 0}); }
    missing = 0;
    turn();
    for (int i = 0; i < W * H; i++) grid[i].n = 0;
    for (int i = 0; i < enemies.n; i++) push(&grid[(int)(enemies.at[i].y * SIDE) * W + (int)(enemies.at[i].x * SIDE)], i);
    for (int i = 0; i < enemies.n; i++) {
        Enemy* e = &enemies.at[i];
        int crowd = 0;
        AROUND(e->x, e->y, 16, crowd++;);
        float dx = hero.x - e->x, dy = hero.y - e->y;
        float far_ = sqrtf(dx * dx + dy * dy), pace = e->speed / crowd;
        e->vx = far_ > 4 ? dx / far_ * pace : 0;
        e->vy = far_ > 4 ? dy / far_ * pace : 0;
    }
    fire(hero.x, hero.y);
    int kept = 0;
    for (int i = 0; i < shots.n; i++) {
        Shot s = shots.at[i];
        bool hit = false;
        AROUND(s.x, s.y, 8, other->hp -= s.damage; hit = true;);
        if (--s.life > 0 && !hit) shots.at[kept++] = s;
    }
    shots.n = kept;
    kept = 0;
    for (int i = 0; i < enemies.n; i++) {
        Enemy e = enemies.at[i];
        float dx = hero.x - e.x, dy = hero.y - e.y;
        if (e.hp <= 0) {
            score++;
            for (int k = 0; k < 8; k++) push(&sparks, (Shot){e.x, e.y, k / 2 * 40.0f - 60, k % 2 * 100.0f - 50, 0, 30});
        } else if (dx * dx + dy * dy < 144) {
            hurt++;
        } else {
            enemies.at[kept++] = e;
            continue;
        }
        missing++;
    }
    enemies.n = kept;
    age(&sparks);
    go();
    MOVE(enemies);
    MOVE(shots);
    MOVE(sparks);
}
static double game_plain(void) {
    double t = median(600, game_frame);
    for (int i = 0; i < enemies.n; i++) {
        Enemy* e = &enemies.at[i];
        ADD(e->x, e->y, e->vx, e->vy, e->hp);
    }
    ADD_ALL(shots);
    ADD_ALL(sparks);
    ADD(score, hurt);
    return t;
}

#ifdef __AVX2__
#define WIDE 8
typedef __m256 V;
typedef __m256i N;
#define V_(name) _mm256_##name##_ps
#define N_(name) _mm256_##name
#define LESS(a, b) _mm256_cmp_ps(a, b, _CMP_LT_OQ)
#define LESS_OR_SAME(a, b) _mm256_cmp_ps(a, b, _CMP_LE_OQ)
#define LOAD_N(p) _mm256_loadu_si256((const N*)(p))
#define STORE_N(p, n) _mm256_storeu_si256((N*)(p), n)
#define CAST_N _mm256_castsi256_ps
#else
#define WIDE 4
typedef __m128 V;
typedef __m128i N;
#define V_(name) _mm_##name##_ps
#define N_(name) _mm_##name
#define LESS _mm_cmplt_ps
#define LESS_OR_SAME _mm_cmple_ps
#define LOAD_N(p) _mm_loadu_si128((const N*)(p))
#define STORE_N(p, n) _mm_storeu_si128((N*)(p), n)
#define CAST_N _mm_castsi128_ps
#endif
// How many of the lowest eight bits are set. Without AVX2 there may be no instruction for it, and four bits fit in a table.
#define ONES(bits) (WIDE == 8 ? __builtin_popcount(bits) : (int)(0x4332322132212110u >> (bits) * 4 & 7))

// Squares a little larger than the farthest search, with empty ones around them. So the enemies within 16 are always
// in 3 by 3 squares, and those within 8 in 2 by 2.
#define PER (1 / 16.016f)
#define ACROSS (3072 / 16 + 5)
#define DOWN (1536 / 16 + 5)
// Where each square's enemies start, one further along: square s starts at first[s - 1].
static int first[ACROSS * DOWN + 1];
// The enemies are kept in the order of the squares. These are the lists they are sorted into, with room to read past the
// end. Their speed isn't stored, because it is always 60.
static struct { float x[ENEMIES + 16], y[ENEMIES + 16], hp[ENEMIES + 16]; } sorted[2], *en = &sorted[0], *to = &sorted[1];
static float evx[ENEMIES + 16], evy[ENEMIES + 16];
static Numbers dead, spark_life;
static Columns sp;

// The first of the squares to search for the next few places, or their own squares when `reach` is 0 and `span` 1.
static inline void squares(const float* x, const float* y, float reach, int span, int* to_) {
    V per = V_(set1)(PER), start = V_(set1)(2 - reach * PER), one = V_(set1)(1);
    V column = V_(add)(V_(mul)(V_(loadu)(x), per), start), row = V_(add)(V_(mul)(V_(loadu)(y), per), start);
    column = V_(min)(V_(max)(column, one), V_(set1)(ACROSS - span));
    row = V_(min)(V_(max)(row, one), V_(set1)(DOWN - span));
    N line = N_(madd_epi16)(N_(cvttps_epi32)(row), N_(set1_epi32)(ACROSS));
    STORE_N(to_, N_(add_epi32)(line, N_(cvttps_epi32)(column)));
}
static void sort(void) {
    memset(first, 0, sizeof first);
    for (int i = 0; i < ENEMIES; i += WIDE) squares(&en->x[i], &en->y[i], 0, 1, &cell[i]);
    for (int i = 0; i < ENEMIES; i++) first[cell[i]]++;
    for (int i = 0, n = 0; i < ACROSS * DOWN; i++) { int k = first[i]; first[i] = n; n += k; }
    float *restrict x = to->x, *restrict y = to->y, *restrict hp = to->hp;
    for (int i = 0; i < ENEMIES; i++) {
        int at = first[cell[i]]++;
        x[at] = en->x[i];
        y[at] = en->y[i];
        hp[at] = en->hp[i];
    }
    void* other = en;
    en = to;
    to = other;
}
// Runs its last argument for a few enemies at a time, with a bit in `bits` for each one from `at` on that is near. The first
// few of every line are looked at without asking whether there are any, because a wrong guess of the processor costs more.
#define EACH_NEAR(px, py, within, span, square, ...) do { \
    const float *restrict xs = en->x, *restrict ys = en->y; \
    V x_ = V_(set1)(px), y_ = V_(set1)(py), limit = V_(set1)(within * within); \
    for (int line = 0; line < span; line++) { \
        const int* starts = &first[square + line * ACROSS - 1]; \
        size_t at = (unsigned)starts[0], to_ = (unsigned)starts[span]; \
        do { \
            V dx = V_(sub)(V_(loadu)(&xs[at]), x_), dy = V_(sub)(V_(loadu)(&ys[at]), y_); \
            unsigned bits = V_(movemask)(LESS(V_(add)(V_(mul)(dx, dx), V_(mul)(dy, dy)), limit)); \
            bits &= ~(~0ull << (to_ - at < 32 ? to_ - at : 32)); \
            __VA_ARGS__ \
        } while ((at += WIDE) < to_); \
    } \
} while (0)

// Takes one off every life and removes those that have none left.
static void age_all(Columns* c, Numbers* life) {
    N one = N_(set1_epi32)(1);
    for (int i = 0; i < life->n; i += WIDE) {
        N left = N_(sub_epi32)(LOAD_N(&life->at[i]), one);
        STORE_N(&life->at[i], left);
        unsigned bits = V_(movemask)(CAST_N(N_(cmpgt_epi32)(one, left)));
        for (; bits; bits &= bits - 1) push(&dead, i + __builtin_ctz(bits));
    }
    while (dead.n) {
        int i = dead.at[--dead.n];
        // Past the end, where the last few were read together with nothing.
        if (i >= life->n) continue;
        drop4(c, i);
        drop(life, i);
    }
}

static void game_frame4(void) {
    for (int i = ENEMIES - missing; i < ENEMIES; i++) { roll(); en->x[i] = sx * 0.75f; en->y[i] = sy * 0.75f; en->hp[i] = 3; }
    turn();
    sort();
    V px = V_(set1)(hero.x), py = V_(set1)(hero.y);
    int square[WIDE];
    float crowd_of[WIDE];
    for (int i = 0; i < ENEMIES; i += WIDE) {
        squares(&en->x[i], &en->y[i], 16.002f, 3, square);
        for (int k = 0; k < WIDE; k++) {
            int crowd = 0;
            EACH_NEAR(en->x[i + k], en->y[i + k], 16.0f, 3, square[k], crowd += ONES(bits););
            crowd_of[k] = crowd;
        }
        V dx = V_(sub)(px, V_(loadu)(&en->x[i])), dy = V_(sub)(py, V_(loadu)(&en->y[i]));
        V apart = V_(add)(V_(mul)(dx, dx), V_(mul)(dy, dy)), far_ = V_(sqrt)(apart);
        V pace = V_(div)(V_(set1)(60), V_(loadu)(crowd_of)), moves = LESS(V_(set1)(4), far_);
        V_(storeu)(&evx[i], V_(and)(moves, V_(mul)(V_(div)(dx, far_), pace)));
        V_(storeu)(&evy[i], V_(and)(moves, V_(mul)(V_(div)(dy, far_), pace)));
    }
    fire4(hero.x, hero.y);
    for (int i = 0; i < life.n; i += WIDE) {
        squares(&s.x.at[i], &s.y.at[i], 8.001f, 2, square);
        for (int k = i; k < least(i + WIDE, life.n); k++) {
            int hit = 0;
            EACH_NEAR(s.x.at[k], s.y.at[k], 8.0f, 2, square[k - i], for (; bits; bits &= bits - 1) { en->hp[at + __builtin_ctz(bits)] -= 1; hit = 1; });
            // This is its last frame.
            if (hit) life.at[k] = 1;
        }
    }
    age_all(&s, &life);
    for (int i = 0; i < ENEMIES; i += WIDE) {
        V dx = V_(sub)(px, V_(loadu)(&en->x[i])), dy = V_(sub)(py, V_(loadu)(&en->y[i]));
        V close = LESS(V_(add)(V_(mul)(dx, dx), V_(mul)(dy, dy)), V_(set1)(144));
        unsigned bits = V_(movemask)(V_(or)(close, LESS_OR_SAME(V_(loadu)(&en->hp[i]), V_(setzero)())));
        for (; bits; bits &= bits - 1) push(&dead, i + __builtin_ctz(bits));
    }
    missing = dead.n;
    // From the end, so that the enemy that takes the place of a dead one is alive.
    for (int last = ENEMIES - 1; dead.n; last--) {
        int i = dead.at[--dead.n];
        if (en->hp[i] <= 0) {
            score++;
            for (int k = 0; k < 8; k++) {
                push4(&sp, en->x[i], en->y[i], k / 2 * 40.0f - 60, k % 2 * 100.0f - 50);
                push(&spark_life, 30);
            }
        } else {
            hurt++;
        }
        en->x[i] = en->x[last];
        en->y[i] = en->y[last];
        en->hp[i] = en->hp[last];
        evx[i] = evx[last];
        evy[i] = evy[last];
    }
    age_all(&sp, &spark_life);
    go();
    for (int i = 0; i < ENEMIES - missing; i++) { en->x[i] += evx[i] * DT; en->y[i] += evy[i] * DT; }
    move4(&s);
    move4(&sp);
}
static double game_tuned(void) {
    double t = median(600, game_frame4);
    for (int i = 0; i < ENEMIES - missing; i++) ADD(en->x[i], en->y[i], evx[i], evy[i], en->hp[i]);
    add4(&s);
    add4(&sp);
    ADD(score, hurt);
    return t;
}

int main(int count, char** args) {
    struct { const char* rule; double (*run[2])(void); } rules[] = {
        {"chase", {chase_plain, chase_tuned}},
        {"follow", {follow_plain, follow_tuned}},
        {"hits", {hits_plain, hits_tuned}},
        {"spray", {spray_plain, spray_tuned}},
        {"game", {game_plain, game_tuned}},
    };
    for (int i = 0; count > 2 && i < 5; i++)
        if (!strcmp(args[1], rules[i].rule)) {
            double t = rules[i].run[!strcmp(args[2], "tuned")]();
            printf("%.6f %08x %.3f\n", t, hash, total);
            return 0;
        }
    return 2;
}
