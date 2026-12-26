# The engine against itself

`bench.na` measures one version of NoirEngine through its tool, so that two versions can be compared. On Windows, in the folder of the engine's sources, with other programs closed:

```sh
noira build bench/engine/bench.na --out bench.exe
bench.exe measure path/to/noir.exe results.txt
bench.exe table bench/engine/results/0.0.335-workstation.txt results.txt
```

It takes about five minutes. The windows open on a desktop of their own, so none of them is seen and the mouse and the keyboard stay free. With `NOIR_BENCH_CORES=65535`, everything runs on the first 16 cores only, which on some processors are the fast ones.

It measures, five times each:

- how long `noir check`, `new` and `export` take, and one frame of a game whose rules just changed
- how long a frame of each sample game takes without a window, and how much memory the game has. Up to v0.0.357 this had a hash of the state every 60 frames in it, which is slow for games with thousands of things
- the same for a pyramid of 210 boxes, 500 balls between two walls, 300 crates and balls in 3D, and 20,000 squares that bounce
- some of these in a window of 1920x1080, without waiting for the screen: the time from the start to the end of the first frame, how long a frame takes, and the memory

A game in 3D also says how long the graphics card takes for each step of a frame, when it is started with `NOIR_BENCH_STATS=passes`. `passes_ms` has the views of the shadows, the scene, the steps for `Post`, and the window, in this order.

## Results

`results` has what was measured, one file for each version and computer. Version 0.0.335 is the last one that was measured with the engine in Rust.

- `workstation` is an Intel Core i7-14700K with its own graphics, a UHD 770, under Windows.
- `playstation` is an AMD Ryzen 7 5700X3D with an NVIDIA GeForce RTX 4070 Ti SUPER, under Windows. A script did the same as `bench.na` there, for fewer games and without the sizes.
