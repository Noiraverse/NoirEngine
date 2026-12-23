// The tuned game once more, for processors with AVX2. The enemies stay sorted: only those that change square, arrive or
// die are moved.
#pragma once
#include <array>
constexpr auto KEEP = [] {
    std::array<std::array<uint8_t, 8>, 256> table{};
    for (int bits = 0; bits < 256; bits++)
        for (int k = 0, n = 0; k < 8; k++)
            if (bits >> k & 1) table[bits][n++] = uint8_t(k);
    return table;
}();
// Like Sorted::near_, with the instruction that keeps the lowest bits.
template <int SPAN, class Found>
inline void look(const int* first, const float* x, const float* y, const float* px, const float* py, float within, int square, Found found) {
    V cx = _mm256_broadcast_ss(px), cy = _mm256_broadcast_ss(py), reach = _mm256_set1_ps(within * within);
#pragma clang loop unroll(full)
    for (int line = 0; line < SPAN; line++) {
        const int* starts = &first[square + line * Sorted::ACROSS - 1];
        size_t at = unsigned(starts[0]), to = unsigned(starts[SPAN]);
        do {
            V dx = _mm256_sub_ps(_mm256_loadu_ps(x + at), cx), dy = _mm256_sub_ps(_mm256_loadu_ps(y + at), cy);
            unsigned bits = unsigned(_mm256_movemask_ps(LESS(_mm256_add_ps(_mm256_mul_ps(dx, dx), _mm256_mul_ps(dy, dy)), reach)));
            found(at, _bzhi_u32(bits, unsigned(std::min<size_t>(to - at, 255))));
        } while ((at += 8) < to);
    }
}
struct Mover { int square; float x, y, hp; int next; };

// A function of its own, so that the compiler can keep everything it needs in registers.
[[gnu::noinline]] void steer(int n, const int* __restrict starts, const int* __restrict psq, const float* __restrict px, const float* __restrict py,
    float* __restrict pvx, float* __restrict pvy, V hx, V hy) {
    constexpr int A = Sorted::ACROSS;
    for (int i = 0; i < n; i += 8) {
        alignas(32) int crowds[8] = {1, 1, 1, 1, 1, 1, 1, 1};
        for (int k = 0; k < std::min(8, n - i); k++) {
            int crowd = 0;
            look<3>(starts, px, py, px + i + k, py + i + k, 16, psq[i + k] - A - 1, [&](size_t, unsigned bits) { crowd += ones(bits); });
            crowds[k] = crowd;
        }
        V dx = _mm256_sub_ps(hx, _mm256_loadu_ps(px + i)), dy = _mm256_sub_ps(hy, _mm256_loadu_ps(py + i));
        V far_ = _mm256_sqrt_ps(_mm256_add_ps(_mm256_mul_ps(dx, dx), _mm256_mul_ps(dy, dy)));
        V pace = _mm256_div_ps(_mm256_set1_ps(60), _mm256_cvtepi32_ps(LOAD_N(crowds))), moves = LESS(_mm256_set1_ps(4), far_);
        _mm256_storeu_ps(pvx + i, _mm256_and_ps(moves, _mm256_mul_ps(_mm256_div_ps(dx, far_), pace)));
        _mm256_storeu_ps(pvy + i, _mm256_and_ps(moves, _mm256_mul_ps(_mm256_div_ps(dy, far_), pace)));
    }
}

// The same for the shots that look for enemies.
template <class Fly, class One>
[[gnu::noinline]] void hit_(size_t many, const int* __restrict starts, const float* __restrict px, const float* __restrict py, float* __restrict php, Flying& shots, Fly fly, One fly_one) {
    for (size_t i = 0; i < many; i += 8) {
        int square[8];
        const float *shot_x = shots.c.x.data() + i, *shot_y = shots.c.y.data() + i;
        Sorted::squares(shot_x, shot_y, 8.001f, 2, square);
        unsigned hit = 0;
        size_t here = std::min<size_t>(8, many - i);
        for (size_t k = 0; k < here; k++)
            look<2>(starts, px, py, shot_x + k, shot_y + k, 8, square[k], [&](size_t at, unsigned bits) {
                for (; bits; bits &= bits - 1) php[at + first_bit(bits)] -= 1, hit |= 1u << k;
            });
        if (here == 8) fly(shots, i, hit);
        else for (size_t k = 0; k < here; k++) fly_one(shots, i + k, hit >> k & 1);
    }
}

double game_kept(int frames, Sum& sum) {
    Dice dice;
    Hero hero;
    constexpr int A = Sorted::ACROSS, CELLS = (A * Sorted::DOWN + 23) / 8 * 8;
    const int ROOM = ENEMIES + 32;
    int missing = ENEMIES, score = 0, hurt = 0, n = 0, frame = 0;
    std::vector<int> count(CELLS), first(CELLS), head(CELLS, -1), sq(ROOM), old_sq(ROOM);
    std::vector<uint64_t> used(CELLS / 64 + 1);
    std::vector<Mover> movers;
    movers.reserve(ENEMIES * 2);
    Column x(ROOM), y(ROOM), hp(ROOM), vx(ROOM), vy(ROOM), old_x(ROOM), old_y(ROOM), old_hp(ROOM);
    std::vector<std::array<float, 5>> end;
    Flying shots, sparks;
    // Ages and moves eight that fly. hit has a bit for each that is used up anyway.
    auto fly = [](Flying& f, size_t i, unsigned hit) {
        N left = _mm256_sub_epi32(LOAD_N(&f.life[i]), _mm256_set1_epi32(1));
        STORE_N(&f.life[i], left);
        unsigned bits = hit | unsigned(_mm256_movemask_ps(CAST_N(_mm256_cmpgt_epi32(_mm256_set1_epi32(1), left))));
        for (; bits; bits &= bits - 1) f.dead.push_back(int(i) + first_bit(bits));
        for (auto [p, v] : {std::pair(&f.c.x[i], &f.c.vx[i]), std::pair(&f.c.y[i], &f.c.vy[i])})
            _mm256_storeu_ps(p, _mm256_add_ps(_mm256_loadu_ps(p), _mm256_mul_ps(_mm256_loadu_ps(v), _mm256_set1_ps(DT))));
    };
    // Those left after the last eight.
    auto fly_one = [](Flying& f, size_t i, bool hit) {
        if (--f.life[i] <= 0 || hit) f.dead.push_back(int(i));
        f.c.x[i] += f.c.vx[i] * DT, f.c.y[i] += f.c.vy[i] * DT;
    };
    auto bury = [](Flying& f) {
        for (; !f.dead.empty(); f.dead.pop_back()) {
            drop(f.c, f.dead.back());
            f.life[f.dead.back()] = f.life.back();
            f.life.pop_back();
        }
    };
    double t = median(frames, [&] {
        bool last = ++frame == frames;
        for (int i = 0; i < missing; i++) {
            dice.roll();
            float at_x[8] = {dice.sx * 0.75f}, at_y[8] = {dice.sy * 0.75f};
            int to[8];
            Sorted::squares(at_x, at_y, 0, 1, to);
            movers.push_back({to[0], at_x[0], at_y[0], 3, 0});
            count[to[0]]++;
        }
        missing = 0;
        hero.turn();
        // Where each square ends.
        N carry = _mm256_setzero_si256();
        for (int i = 0; i < CELLS; i += 8) {
            N v = LOAD_N(&count[i]);
            v = _mm256_add_epi32(v, _mm256_slli_si256(v, 4));
            v = _mm256_add_epi32(v, _mm256_slli_si256(v, 8));
            N low = _mm256_permute2x128_si256(v, v, 0x08);
            v = _mm256_add_epi32(_mm256_add_epi32(v, _mm256_shuffle_epi32(low, 0xff)), carry);
            STORE_N(&first[i], v);
            carry = _mm256_permutevar8x32_epi32(v, _mm256_set1_epi32(7));
        }
        for (int i = 0; i < int(movers.size()); i++) {
            int s = movers[i].square;
            movers[i].next = std::exchange(head[s], i);
            used[s / 64] |= 1ull << s % 64;
        }
        x.swap(old_x), y.swap(old_y), hp.swap(old_hp), sq.swap(old_sq);
        {
            const float *fx = old_x.data(), *fy = old_y.data(), *fhp = old_hp.data();
            const int* fsq = old_sq.data();
            float *tx = x.data(), *ty = y.data(), *thp = hp.data();
            int *tsq = sq.data(), from = 0, put = 0;
            auto run = [&](int to) {
                for (; from < to; from += 8) {
                    _mm256_storeu_ps(tx + from + put, _mm256_loadu_ps(fx + from));
                    _mm256_storeu_ps(ty + from + put, _mm256_loadu_ps(fy + from));
                    _mm256_storeu_ps(thp + from + put, _mm256_loadu_ps(fhp + from));
                    STORE_N(tsq + from + put, LOAD_N(fsq + from));
                }
                from = to;
            };
            for (size_t word = 0; word < used.size(); word++)
                for (uint64_t bits = std::exchange(used[word], 0); bits; bits &= bits - 1) {
                    int s = int(word) * 64 + std::countr_zero(bits), here = 0;
                    for (int m = head[s]; m >= 0; m = movers[m].next) here++;
                    // Those that stayed here or before come first.
                    run(first[s] - put - here);
                    for (int m = std::exchange(head[s], -1); m >= 0; m = movers[m].next) {
                        int at = from + put++;
                        tx[at] = movers[m].x, ty[at] = movers[m].y, thp[at] = movers[m].hp, tsq[at] = s;
                    }
                }
            run(n);
            n += put;
            movers.clear();
        }
        const int* starts = first.data();
        float *px = x.data(), *py = y.data(), *php = hp.data(), *pvx = vx.data(), *pvy = vy.data();
        int* psq = sq.data();
        V hx = _mm256_set1_ps(hero.x), hy = _mm256_set1_ps(hero.y);
        steer(n, starts, psq, px, py, pvx, pvy, hx, hy);
        for (int i = 0; i < 100; i++) {
            dice.roll();
            shots.push(hero.x, hero.y, (dice.sx - 2048) * 0.125f, (dice.sy - 1019) * 0.25f, 64 + dice.sx / 64);
        }
        size_t many = shots.life.size();
        shots.c.x.reserve(many + 8), shots.c.y.reserve(many + 8);
        hit_(many, starts, px, py, php, shots, fly, fly_one);
        bury(shots);
        // Enemies die, move and find their next square in one go.
        int kept = 0;
        V dt = _mm256_set1_ps(DT);
        for (int i = 0; i < n; i += 8) {
            V ex = _mm256_loadu_ps(px + i), ey = _mm256_loadu_ps(py + i), health = _mm256_loadu_ps(php + i);
            V dx = _mm256_sub_ps(hx, ex), dy = _mm256_sub_ps(hy, ey);
            V close = LESS(_mm256_add_ps(_mm256_mul_ps(dx, dx), _mm256_mul_ps(dy, dy)), _mm256_set1_ps(144));
            unsigned gone = unsigned(_mm256_movemask_ps(_mm256_or_ps(close, LESS_OR_SAME(health, _mm256_setzero_ps()))));
            alignas(32) float nx[8], ny[8];
            alignas(32) int next[8], old[8];
            V mx = _mm256_add_ps(ex, _mm256_mul_ps(_mm256_loadu_ps(pvx + i), dt)), my = _mm256_add_ps(ey, _mm256_mul_ps(_mm256_loadu_ps(pvy + i), dt));
            _mm256_store_ps(nx, mx), _mm256_store_ps(ny, my);
            Sorted::squares(nx, ny, 0, 1, next);
            N was = LOAD_N(psq + i);
            unsigned all = n - i < 8 ? (1u << (n - i)) - 1 : 255;
            unsigned stay = unsigned(_mm256_movemask_ps(CAST_N(_mm256_cmpeq_epi32(LOAD_N(next), was)))) & ~gone & all;
            if (last)
                for (unsigned bits = all & ~gone; bits; bits &= bits - 1) {
                    int k = first_bit(bits);
                    end.push_back({nx[k], ny[k], pvx[i + k], pvy[i + k], php[i + k]});
                }
            if (unsigned bits = all & ~stay) {
                STORE_N(old, was);
                for (; bits; bits &= bits - 1) {
                    int k = first_bit(bits);
                    count[old[k]]--;
                    if (!(gone >> k & 1)) {
                        count[next[k]]++;
                        movers.push_back({next[k], nx[k], ny[k], php[i + k], 0});
                        continue;
                    }
                    missing++;
                    if (php[i + k] <= 0) {
                        score++;
                        for (int s = 0; s < 8; s++) sparks.push(px[i + k], py[i + k], s / 2 * 40.0f - 60, s % 2 * 100.0f - 50, 30);
                    } else {
                        hurt++;
                    }
                }
            }
            N order = _mm256_cvtepu8_epi32(_mm_loadl_epi64((const __m128i*)KEEP[stay].data()));
            _mm256_storeu_ps(px + kept, _mm256_permutevar8x32_ps(mx, order));
            _mm256_storeu_ps(py + kept, _mm256_permutevar8x32_ps(my, order));
            _mm256_storeu_ps(php + kept, _mm256_permutevar8x32_ps(health, order));
            STORE_N(psq + kept, _mm256_permutevar8x32_epi32(was, order));
            kept += ones(stay);
        }
        n = kept;
        size_t i = 0;
        for (; i + 8 <= sparks.life.size(); i += 8) fly(sparks, i, 0);
        for (; i < sparks.life.size(); i++) fly_one(sparks, i, false);
        bury(sparks);
        hero.move();
    });
    for (auto& e : end) sum.add({e[0], e[1], e[2], e[3], e[4]});
    for (auto* f : {&shots, &sparks})
        for (size_t i = 0; i < f->life.size(); i++) sum.add({f->c.x[i], f->c.y[i], f->c.vx[i], f->c.vy[i]});
    sum.add({float(score), float(hurt)});
    return t;
}
