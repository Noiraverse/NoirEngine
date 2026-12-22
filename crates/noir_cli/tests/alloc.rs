//! The counting allocator, the engine's only memory-unsafe code that runs on
//! every platform. `cargo +nightly miri test -p noir_cli --test alloc` runs
//! this under Miri, which stops at any misuse of memory.

use noir_cli::alloc::{Counting, live_bytes};

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn the_count_follows_every_kind_of_allocation() {
    const N: isize = 1 << 20;
    let start = live_bytes();
    // Other threads of the test runner may allocate a little too.
    let near = |want: isize| {
        let got = live_bytes() - start;
        assert!((got - want).abs() < N / 8, "{got} live bytes, not {want}");
    };
    let mut a: Vec<u8> = Vec::with_capacity(N as usize);
    near(N);
    a.extend([1, 2, 3]);
    a.reserve_exact(2 * N as usize);
    near(2 * N);
    a.shrink_to(N as usize);
    near(N);
    assert_eq!(a, [1, 2, 3]);
    let zeroed = vec![0u8; N as usize];
    near(2 * N);
    assert_eq!(zeroed[N as usize - 1], 0);
    drop(a);
    drop(zeroed);
    near(0);
}
