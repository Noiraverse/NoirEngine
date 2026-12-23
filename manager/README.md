# The project manager

`noir projects` opens a window with your NoirEngine games. It lists them with a picture, a folder and a date, and it can search, make, import, run and remove them. Removing takes a game off the list and leaves its files alone.

It is written in [Noira](https://github.com/Noiraverse/Noira) with [Noice](https://github.com/Noiraverse/Noice), and works on Windows and Linux. On Linux, only its tests without a window run so far. Macs are paused: the code for them is here, but nobody tests it. The first time, `noir projects` builds it. After that it opens without internet.

It draws with [SDL 3.4.22](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22), which `noir projects` downloads on Windows and Macs. SDL has no ready file for Linux, so install version 3.4 or later from your system there. On Ubuntu 26.04, that is `sudo apt install libsdl3-0`.

## Files

- `manager.na`: the list, the pages, and starting games. It needs no window.
- `desk.na` and `projects.na`: the program in its window.
- `art.txt`: the logo, the cat and the icons. `python tools/manager_art.py` makes it.
- `libraries/noice`: a copy of Noice 0.0.20. Change it there first.

## Tests

`cargo test -p noir_cli projects` builds everything and runs `tests.na`. `check.na` works the whole program in a hidden window, with clicks and keys that go through SDL3. That part needs a screen and a release build of `noir`, so it only runs with `NOIR_WINDOW=1` set. GitHub does that on Windows.

## What to know

- A game stays open when you close this window. If you close it while a game written in Rust is still being built, the build stops too.
- When a game written in Rust crashes, this program doesn't notice. It only knows about games that end by themselves.
- A game written in Rust may have no picture until you run it from here once.
- Typing in the list searches the names and folders, and Escape shows all games again. `duong` finds `Đường` too.
