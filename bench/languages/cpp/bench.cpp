// The four rules and the game in C++. Usage: bench <rule> <plain|tuned>. See ../README.md for what every version must do.
#include <algorithm>
#include <bit>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <utility>
#include <vector>
#include <immintrin.h>

const float DT = 1.0f / 60.0f;
const float PX = 1536, PY = 764;
const int ENEMIES = 10000, SHOTS = 1000;

struct Dice {
    int sx = 1, sy = 1;
    void roll() { sx = (sx * 1229 + 1) % 4096; sy = (sy * 1013 + 7) % 2039; }
};

struct Sum {
    uint32_t hash = 0;
    double total = 0;
    void add(std::initializer_list<float> values) {
        uint32_t h = 2166136261u;
        for (float v : values) {
            uint32_t bits;
            memcpy(&bits, &v, 4);
            h = (h ^ bits) * 16777619u;
            total += v;
        }
        hash += h;
    }
};

template <class Frame> double median(int frames, Frame frame) {
    std::vector<double> times;
    for (int i = 0; i < frames; i++) {
        auto start = std::chrono::steady_clock::now();
        frame();
        std::chrono::duration<double, std::milli> t = std::chrono::steady_clock::now() - start;
        if (i >= frames / 2) times.push_back(t.count());
    }
    std::sort(times.begin(), times.end());
    return times[times.size() / 2];
}

// Plain: a list of structs with everything an enemy has, and the rule as a loop.

struct Enemy { float x, y, vx, vy, speed, hp; int target; };
struct Shot { float x, y, vx, vy, damage; int life; };

std::vector<Enemy> enemies(Dice& dice) {
    std::vector<Enemy> list;
    for (int i = 0; i < ENEMIES; i++) {
        dice.roll();
        list.push_back({dice.sx * 0.75f, dice.sy * 0.75f, 0, 0, 30, 100, 0});
    }
    return list;
}
template <class T> void move(std::vector<T>& things) {
    for (auto& t : things) { t.x += t.vx * DT; t.y += t.vy * DT; }
}
void walk(Enemy& e, float tx, float ty) {
    float dx = tx - e.x, dy = ty - e.y;
    float far_ = std::sqrt(dx * dx + dy * dy);
    if (far_ > 4) {
        e.vx = dx / far_ * e.speed;
        e.vy = dy / far_ * e.speed;
    } else {
        e.vx = e.vy = 0;
    }
}

double chase_plain(int frames, Sum& sum) {
    Dice dice;
    auto list = enemies(dice);
    double t = median(frames, [&] {
        for (auto& e : list) walk(e, PX, PY);
        move(list);
    });
    for (auto& e : list) sum.add({e.x, e.y, e.vx, e.vy});
    return t;
}
double follow_plain(int frames, Sum& sum) {
    Dice dice;
    auto list = enemies(dice);
    for (auto& e : list) { dice.roll(); e.target = dice.sx * 625 / 256; }
    double t = median(frames, [&] {
        for (auto& e : list) walk(e, list[e.target].x, list[e.target].y);
        move(list);
    });
    for (auto& e : list) sum.add({e.x, e.y, e.vx, e.vy});
    return t;
}
double hits_plain(int frames, Sum& sum) {
    Dice dice;
    auto list = enemies(dice);
    for (auto& e : list) e.vy = 15;
    std::vector<Shot> shots;
    for (int i = 0; i < SHOTS; i++) { dice.roll(); shots.push_back({dice.sx * 0.75f, dice.sy * 0.75f, 60, 0, 1, 0}); }
    double t = median(frames, [&] {
        for (auto& s : shots)
            for (auto& e : list) {
                float dx = e.x - s.x, dy = e.y - s.y;
                if (dx * dx + dy * dy < 64) e.hp -= s.damage;
            }
        move(list);
        move(shots);
    });
    for (auto& e : list) sum.add({e.x, e.y, e.hp});
    return t;
}
double spray_plain(int frames, Sum& sum) {
    Dice dice;
    std::vector<Shot> shots;
    double t = median(frames, [&] {
        for (int i = 0; i < 100; i++) {
            dice.roll();
            shots.push_back({PX, PY, (dice.sx - 2048) * 0.125f, (dice.sy - 1019) * 0.25f, 1, 64 + dice.sx / 64});
        }
        std::erase_if(shots, [](Shot& s) { return --s.life <= 0; });
        move(shots);
    });
    for (auto& s : shots) sum.add({s.x, s.y, s.vx, s.vy});
    return t;
}

// Tuned: one array per field, four at a time with SSE2, a grid for the hits, and dead shots swapped with the last one.

using Column = std::vector<float>;

struct Columns {
    Column x, y, vx, vy;
    void push(float px, float py, float pvx, float pvy) {
        x.push_back(px); y.push_back(py); vx.push_back(pvx); vy.push_back(pvy);
    }
    void move() {
        size_t n = x.size(), i = 0;
        __m128 dt = _mm_set1_ps(DT);
        for (; i + 4 <= n; i += 4) {
            _mm_storeu_ps(&x[i], _mm_add_ps(_mm_loadu_ps(&x[i]), _mm_mul_ps(_mm_loadu_ps(&vx[i]), dt)));
            _mm_storeu_ps(&y[i], _mm_add_ps(_mm_loadu_ps(&y[i]), _mm_mul_ps(_mm_loadu_ps(&vy[i]), dt)));
        }
        for (; i < n; i++) { x[i] += vx[i] * DT; y[i] += vy[i] * DT; }
    }
};
// ENEMIES is a multiple of four, so there are no leftovers.
void walk4(Columns& c, const Column& speed, size_t i, __m128 tx, __m128 ty) {
    __m128 dx = _mm_sub_ps(tx, _mm_loadu_ps(&c.x[i])), dy = _mm_sub_ps(ty, _mm_loadu_ps(&c.y[i]));
    __m128 far_ = _mm_sqrt_ps(_mm_add_ps(_mm_mul_ps(dx, dx), _mm_mul_ps(dy, dy)));
    __m128 moves = _mm_cmpgt_ps(far_, _mm_set1_ps(4)), s = _mm_loadu_ps(&speed[i]);
    _mm_storeu_ps(&c.vx[i], _mm_and_ps(moves, _mm_mul_ps(_mm_div_ps(dx, far_), s)));
    _mm_storeu_ps(&c.vy[i], _mm_and_ps(moves, _mm_mul_ps(_mm_div_ps(dy, far_), s)));
}
Columns enemy_columns(Dice& dice, float vy) {
    Columns c;
    for (int i = 0; i < ENEMIES; i++) { dice.roll(); c.push(dice.sx * 0.75f, dice.sy * 0.75f, 0, vy); }
    return c;
}

double chase_tuned(int frames, Sum& sum) {
    Dice dice;
    auto c = enemy_columns(dice, 0);
    Column speed(ENEMIES, 30);
    double t = median(frames, [&] {
        __m128 px = _mm_set1_ps(PX), py = _mm_set1_ps(PY);
        for (int i = 0; i < ENEMIES; i += 4) walk4(c, speed, i, px, py);
        c.move();
    });
    for (int i = 0; i < ENEMIES; i++) sum.add({c.x[i], c.y[i], c.vx[i], c.vy[i]});
    return t;
}
double follow_tuned(int frames, Sum& sum) {
    Dice dice;
    auto c = enemy_columns(dice, 0);
    Column speed(ENEMIES, 30);
    std::vector<int> target;
    for (int i = 0; i < ENEMIES; i++) { dice.roll(); target.push_back(dice.sx * 625 / 256); }
    double t = median(frames, [&] {
        for (int i = 0; i < ENEMIES; i += 4) {
            const int* at = &target[i];
            walk4(c, speed, i, _mm_setr_ps(c.x[at[0]], c.x[at[1]], c.x[at[2]], c.x[at[3]]),
                  _mm_setr_ps(c.y[at[0]], c.y[at[1]], c.y[at[2]], c.y[at[3]]));
        }
        c.move();
    });
    for (int i = 0; i < ENEMIES; i++) sum.add({c.x[i], c.y[i], c.vx[i], c.vy[i]});
    return t;
}
double hits_tuned(int frames, Sum& sum) {
    const int W = 100, H = 50;
    const float SIDE = 1.0f / 32;
    Dice dice;
    auto c = enemy_columns(dice, 15);
    Column hp(ENEMIES, 100);
    Columns s;
    for (int i = 0; i < SHOTS; i++) { dice.roll(); s.push(dice.sx * 0.75f, dice.sy * 0.75f, 60, 0); }
    Column damage(SHOTS, 1);
    std::vector<int> start(W * H + 1), items(ENEMIES), cell(ENEMIES);
    double t = median(frames, [&] {
        std::fill(start.begin(), start.end(), 0);
        for (int i = 0; i < ENEMIES; i++) start[cell[i] = int(c.y[i] * SIDE) * W + int(c.x[i] * SIDE)]++;
        for (int i = 0, n = 0; i <= W * H; i++) start[i] = n += start[i];
        for (int i = ENEMIES; i-- > 0;) items[--start[cell[i]]] = i;
        for (int k = 0; k < SHOTS; k++) {
            float x = s.x[k], y = s.y[k];
            int left = std::max(0, int((x - 8) * SIDE)), right = std::min(W - 1, int((x + 8) * SIDE));
            int top = std::max(0, int((y - 8) * SIDE)), bottom = std::min(H - 1, int((y + 8) * SIDE));
            for (int row = top; row <= bottom; row++)
                for (int j = start[row * W + left]; j < start[row * W + right + 1]; j++) {
                    int i = items[j];
                    float dx = c.x[i] - x, dy = c.y[i] - y;
                    if (dx * dx + dy * dy < 64) hp[i] -= damage[k];
                }
        }
        c.move();
        s.move();
    });
    for (int i = 0; i < ENEMIES; i++) sum.add({c.x[i], c.y[i], hp[i]});
    return t;
}
double spray_tuned(int frames, Sum& sum) {
    Dice dice;
    Columns c;
    std::vector<int> life;
    double t = median(frames, [&] {
        for (int i = 0; i < 100; i++) {
            dice.roll();
            c.push(PX, PY, (dice.sx - 2048) * 0.125f, (dice.sy - 1019) * 0.25f);
            life.push_back(64 + dice.sx / 64);
        }
        for (size_t i = 0; i < life.size();) {
            if (--life[i] > 0) { i++; continue; }
            // The last one comes here and takes its turn next.
            for (Column* column : {&c.x, &c.y, &c.vx, &c.vy}) { (*column)[i] = column->back(); column->pop_back(); }
            life[i] = life.back();
            life.pop_back();
        }
        c.move();
    });
    for (size_t i = 0; i < life.size(); i++) sum.add({c.x[i], c.y[i], c.vx[i], c.vy[i]});
    return t;
}

// The whole game: 10,000 enemies hunt a player who fires 100 shots a frame. See `game` in the README.

const int W = 96, H = 48;
const float SIDE = 1.0f / 32;

struct Hero {
    float x = PX, y = PY, vx = 90, vy = 60;
    void turn() {
        if (x > 2400) vx = -90;
        if (x < 600) vx = 90;
        if (y > 1100) vy = -60;
        if (y < 400) vy = 60;
    }
    void move() { x += vx * DT; y += vy * DT; }
};
// The cells of the grid, along one side, that something within reach can be in. Empty when it's off the map.
struct Cells { int from, to; };
Cells cells(float at, float within, int end) {
    return {std::max(0, int((at - within) * SIDE)), std::min(end, int((at + within) * SIDE) + 1)};
}

double game_plain(int frames, Sum& sum) {
    Dice dice;
    Hero hero;
    int missing = ENEMIES, score = 0, hurt = 0;
    std::vector<Enemy> enemies;
    std::vector<Shot> shots, sparks;
    std::vector<std::vector<int>> grid(W * H);
    double t = median(frames, [&] {
        for (int i = 0; i < missing; i++) {
            dice.roll();
            enemies.push_back({dice.sx * 0.75f, dice.sy * 0.75f, 0, 0, 60, 3, 0});
        }
        missing = 0;
        hero.turn();
        for (auto& cell : grid) cell.clear();
        for (int i = 0; i < int(enemies.size()); i++) grid[int(enemies[i].y * SIDE) * W + int(enemies[i].x * SIDE)].push_back(i);
        for (auto& e : enemies) {
            int crowd = 0;
            Cells rows = cells(e.y, 16, H), columns = cells(e.x, 16, W);
            for (int row = rows.from; row < rows.to; row++)
                for (int column = columns.from; column < columns.to; column++)
                    for (int other : grid[row * W + column]) {
                        float dx = enemies[other].x - e.x, dy = enemies[other].y - e.y;
                        if (dx * dx + dy * dy < 256) crowd++;
                    }
            float dx = hero.x - e.x, dy = hero.y - e.y;
            float far_ = std::sqrt(dx * dx + dy * dy), speed = e.speed / crowd;
            e.vx = far_ > 4 ? dx / far_ * speed : 0;
            e.vy = far_ > 4 ? dy / far_ * speed : 0;
        }
        for (int i = 0; i < 100; i++) {
            dice.roll();
            shots.push_back({hero.x, hero.y, (dice.sx - 2048) * 0.125f, (dice.sy - 1019) * 0.25f, 1, 64 + dice.sx / 64});
        }
        std::erase_if(shots, [&](Shot& s) {
            bool hit = false;
            Cells rows = cells(s.y, 8, H), columns = cells(s.x, 8, W);
            for (int row = rows.from; row < rows.to; row++)
                for (int column = columns.from; column < columns.to; column++)
                    for (int i : grid[row * W + column]) {
                        float dx = enemies[i].x - s.x, dy = enemies[i].y - s.y;
                        if (dx * dx + dy * dy < 64) {
                            enemies[i].hp -= s.damage;
                            hit = true;
                        }
                    }
            return --s.life <= 0 || hit;
        });
        std::erase_if(enemies, [&](Enemy& e) {
            float dx = hero.x - e.x, dy = hero.y - e.y;
            if (e.hp <= 0) {
                score++;
                for (int i = 0; i < 8; i++) sparks.push_back({e.x, e.y, i / 2 * 40.0f - 60, i % 2 * 100.0f - 50, 0, 30});
            } else if (dx * dx + dy * dy < 144) {
                hurt++;
            } else {
                return false;
            }
            missing++;
            return true;
        });
        std::erase_if(sparks, [](Shot& s) { return --s.life <= 0; });
        hero.move();
        move(enemies);
        move(shots);
        move(sparks);
    });
    for (auto& e : enemies) sum.add({e.x, e.y, e.vx, e.vy, e.hp});
    for (auto* list : {&shots, &sparks})
        for (auto& s : *list) sum.add({s.x, s.y, s.vx, s.vy});
    sum.add({float(score), float(hurt)});
    return t;
}

void drop(Column& column, size_t i) {
    column[i] = column.back();
    column.pop_back();
}
void drop(Columns& c, size_t i) {
    for (Column* column : {&c.x, &c.y, &c.vx, &c.vy}) drop(*column, i);
}
int first_bit(unsigned bits) { return std::countr_zero(bits); }

#ifdef __AVX2__
constexpr int WIDE = 8;
using V = __m256;
using N = __m256i;
#define V_(name) _mm256_##name##_ps
#define N_(name) _mm256_##name
#define LESS(a, b) _mm256_cmp_ps(a, b, _CMP_LT_OQ)
#define LESS_OR_SAME(a, b) _mm256_cmp_ps(a, b, _CMP_LE_OQ)
#define LOAD_N(p) _mm256_loadu_si256((const N*)(p))
#define STORE_N(p, n) _mm256_storeu_si256((N*)(p), n)
#define CAST_N _mm256_castsi256_ps
#else
constexpr int WIDE = 4;
using V = __m128;
using N = __m128i;
#define V_(name) _mm_##name##_ps
#define N_(name) _mm_##name
#define LESS _mm_cmplt_ps
#define LESS_OR_SAME _mm_cmple_ps
#define LOAD_N(p) _mm_loadu_si128((const N*)(p))
#define STORE_N(p, n) _mm_storeu_si128((N*)(p), n)
#define CAST_N _mm_castsi128_ps
#endif

// The enemies, kept in the order of the squares they are in, so that a search reads them from one stretch of memory.
struct Sorted {
    // Squares a little larger than the farthest search, with empty ones around them. So the enemies within 16 are
    // always in 3 by 3 squares, and those within 8 in 2 by 2.
    static constexpr float PER = 1 / 16.016f;
    static constexpr int ACROSS = 3072 / 16 + 5, DOWN = 1536 / 16 + 5;
    // Where each square's enemies start, one further along: square s starts at first[s - 1].
    std::vector<int> first = std::vector<int>(ACROSS * DOWN), square = std::vector<int>(ENEMIES + 16);
    // With room to read past the end. The speed isn't stored, because it is always 60.
    static Column room() { return Column(ENEMIES + 16); }
    Column x = room(), y = room(), hp = room(), vx = room(), vy = room();
    Column old_x = room(), old_y = room(), old_hp = room();

    // The first of the squares to search for the next few places, or their own squares when reach is 0 and span 1.
    static void squares(const float* x, const float* y, float reach, int span, int* to) {
        V per = V_(set1)(PER), start = V_(set1)(2 - reach * PER), one = V_(set1)(1);
        V column = V_(add)(V_(mul)(V_(loadu)(x), per), start), row = V_(add)(V_(mul)(V_(loadu)(y), per), start);
        column = V_(min)(V_(max)(column, one), V_(set1)(float(ACROSS - span)));
        row = V_(min)(V_(max)(row, one), V_(set1)(float(DOWN - span)));
        N line = N_(madd_epi16)(N_(cvttps_epi32)(row), N_(set1_epi32)(ACROSS));
        STORE_N(to, N_(add_epi32)(line, N_(cvttps_epi32)(column)));
    }
    void sort() {
        x.swap(old_x), y.swap(old_y), hp.swap(old_hp);
        std::fill(first.begin(), first.end(), 0);
        int *f = first.data(), *sq = square.data();
        const float *fx = old_x.data(), *fy = old_y.data(), *fhp = old_hp.data();
        float *tx = x.data(), *ty = y.data(), *thp = hp.data();
        for (int i = 0; i < ENEMIES; i += WIDE) squares(fx + i, fy + i, 0, 1, sq + i);
        for (int i = 0; i < ENEMIES; i++) f[sq[i]]++;
        int sum = 0;
        for (int& start : first) sum += std::exchange(start, sum);
        for (int i = 0; i < ENEMIES; i++) {
            int at = f[sq[i]]++;
            tx[at] = fx[i], ty[at] = fy[i], thp[at] = fhp[i];
        }
    }
    // Calls found with a place and a bit for each of the few from there on that are within reach.
    // Static, with plain pointers, so that the compiler knows that what found writes doesn't move the columns.
    template <int SPAN, class Found>
    static void near_(const int* first, const float* x, const float* y, float px, float py, float within, int square, Found found) {
        V x4 = V_(set1)(px), y4 = V_(set1)(py), reach = V_(set1)(within * within);
        for (int line = 0; line < SPAN; line++) {
            const int* starts = &first[square + line * ACROSS - 1];
            size_t at = unsigned(starts[0]), to = unsigned(starts[SPAN]);
            // The first few are looked at without asking whether there are any, because a wrong guess of the processor costs more.
            do {
                V dx = V_(sub)(V_(loadu)(&x[at]), x4), dy = V_(sub)(V_(loadu)(&y[at]), y4);
                unsigned bits = V_(movemask)(LESS(V_(add)(V_(mul)(dx, dx), V_(mul)(dy, dy)), reach));
                found(at, bits & unsigned(~(~0ull << std::min<size_t>(to - at, 32))));
            } while ((at += WIDE) < to);
        }
    }
};
// How many of the lowest eight bits are set. Without AVX2 there may be no instruction for it, and four bits fit in a table.
int ones(unsigned bits) {
#ifdef __AVX2__
    return int(_mm_popcnt_u32(bits));
#else
    return int(0x4332322132212110ull >> bits * 4 & 7);
#endif
}
// Things that fly in a line until their time is up.
struct Flying {
    Columns c;
    std::vector<int> life, dead;
    void push(float x, float y, float vx, float vy, int time) {
        c.push(x, y, vx, vy);
        life.push_back(time);
    }
    // Takes one off every life and removes those that have none left.
    void age() {
        N one = N_(set1_epi32)(1);
        int n = int(life.size()), i = 0;
        for (; i + WIDE <= n; i += WIDE) {
            N left = N_(sub_epi32)(LOAD_N(&life[i]), one);
            STORE_N(&life[i], left);
            for (unsigned bits = V_(movemask)(CAST_N(N_(cmpgt_epi32)(one, left))); bits; bits &= bits - 1) dead.push_back(i + first_bit(bits));
        }
        for (; i < n; i++)
            if (--life[i] <= 0) dead.push_back(i);
        for (; !dead.empty(); dead.pop_back()) {
            drop(c, dead.back());
            life[dead.back()] = life.back();
            life.pop_back();
        }
    }
};

double game_tuned(int frames, Sum& sum) {
    Dice dice;
    Hero hero;
    int missing = ENEMIES, score = 0, hurt = 0;
    Sorted e;
    std::vector<int> dead;
    Flying shots, sparks;
    double t = median(frames, [&] {
        for (int i = ENEMIES - missing; i < ENEMIES; i++) {
            dice.roll();
            e.x[i] = dice.sx * 0.75f, e.y[i] = dice.sy * 0.75f, e.hp[i] = 3;
        }
        hero.turn();
        e.sort();
        const int* first = e.first.data();
        float *x = e.x.data(), *y = e.y.data(), *vx = e.vx.data(), *vy = e.vy.data(), *hp = e.hp.data();
        V px = V_(set1)(hero.x), py = V_(set1)(hero.y);
        int square[WIDE];
        float crowds[WIDE];
        for (int i = 0; i < ENEMIES; i += WIDE) {
            Sorted::squares(x + i, y + i, 16.002f, 3, square);
            for (int k = 0; k < WIDE; k++) {
                int crowd = 0;
                Sorted::near_<3>(first, x, y, x[i + k], y[i + k], 16, square[k], [&](size_t, unsigned bits) { crowd += ones(bits); });
                crowds[k] = float(crowd);
            }
            V dx = V_(sub)(px, V_(loadu)(x + i)), dy = V_(sub)(py, V_(loadu)(y + i));
            V far_ = V_(sqrt)(V_(add)(V_(mul)(dx, dx), V_(mul)(dy, dy)));
            V pace = V_(div)(V_(set1)(60), V_(loadu)(crowds)), moves = LESS(V_(set1)(4), far_);
            V_(storeu)(vx + i, V_(and)(moves, V_(mul)(V_(div)(dx, far_), pace)));
            V_(storeu)(vy + i, V_(and)(moves, V_(mul)(V_(div)(dy, far_), pace)));
        }
        for (int i = 0; i < 100; i++) {
            dice.roll();
            shots.push(hero.x, hero.y, (dice.sx - 2048) * 0.125f, (dice.sy - 1019) * 0.25f, 64 + dice.sx / 64);
        }
        // With room to read past the end.
        size_t n = shots.life.size();
        shots.c.x.reserve(n + WIDE), shots.c.y.reserve(n + WIDE);
        const float *sx = shots.c.x.data(), *sy = shots.c.y.data();
        int* life = shots.life.data();
        for (size_t i = 0; i < n; i += WIDE) {
            Sorted::squares(sx + i, sy + i, 8.001f, 2, square);
            for (size_t k = i; k < std::min(i + WIDE, n); k++)
                Sorted::near_<2>(first, x, y, sx[k], sy[k], 8, square[k - i], [&](size_t at, unsigned bits) {
                    // A shot that hits is in its last frame.
                    for (; bits; bits &= bits - 1) hp[at + first_bit(bits)] -= 1, life[k] = 1;
                });
        }
        shots.age();
        for (int i = 0; i < ENEMIES; i += WIDE) {
            V dx = V_(sub)(px, V_(loadu)(&e.x[i])), dy = V_(sub)(py, V_(loadu)(&e.y[i]));
            V close = LESS(V_(add)(V_(mul)(dx, dx), V_(mul)(dy, dy)), V_(set1)(144));
            V shot = LESS_OR_SAME(V_(loadu)(&e.hp[i]), V_(setzero)());
            for (unsigned bits = V_(movemask)(V_(or)(close, shot)); bits; bits &= bits - 1) dead.push_back(i + first_bit(bits));
        }
        missing = int(dead.size());
        // From the end, so that the enemy that takes the place of a dead one is alive.
        for (int last = ENEMIES - 1; !dead.empty(); dead.pop_back(), last--) {
            int i = dead.back();
            if (e.hp[i] <= 0) {
                score++;
                for (int k = 0; k < 8; k++) sparks.push(e.x[i], e.y[i], k / 2 * 40.0f - 60, k % 2 * 100.0f - 50, 30);
            } else {
                hurt++;
            }
            for (Column* column : {&e.x, &e.y, &e.hp, &e.vx, &e.vy}) (*column)[i] = (*column)[last];
        }
        sparks.age();
        hero.move();
        for (int i = 0; i < ENEMIES - missing; i++) x[i] += vx[i] * DT;
        for (int i = 0; i < ENEMIES - missing; i++) y[i] += vy[i] * DT;
        shots.c.move();
        sparks.c.move();
    });
    for (int i = 0; i < ENEMIES - missing; i++) sum.add({e.x[i], e.y[i], e.vx[i], e.vy[i], e.hp[i]});
    for (auto* f : {&shots, &sparks})
        for (size_t i = 0; i < f->life.size(); i++) sum.add({f->c.x[i], f->c.y[i], f->c.vx[i], f->c.vy[i]});
    sum.add({float(score), float(hurt)});
    return t;
}

#if defined(__AVX2__) && defined(__BMI2__)
#include "kept.h"
#else
const auto game_kept = game_tuned;
#endif

int main(int count, char** args) {
    std::string rule = count > 2 ? args[1] : "", style = count > 2 ? args[2] : "";
    bool tuned = style == "tuned";
    Sum sum;
    double t;
    if (rule == "chase") t = (tuned ? chase_tuned : chase_plain)(600, sum);
    else if (rule == "follow") t = (tuned ? follow_tuned : follow_plain)(600, sum);
    else if (rule == "hits") t = (tuned ? hits_tuned : hits_plain)(120, sum);
    else if (rule == "spray") t = (tuned ? spray_tuned : spray_plain)(600, sum);
    else if (rule == "game") t = (tuned ? game_kept : game_plain)(600, sum);
    else return 2;
    printf("%.6f %08x %.3f\n", t, sum.hash, sum.total);
}
