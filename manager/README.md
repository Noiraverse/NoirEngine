# The project manager

`noir projects` opens a window with your NoirEngine games. It lists them with a picture, a folder and a date, and it can search, make, import, run and remove them. Removing takes a game off the list and leaves its files alone.

It is written in [Noira](https://github.com/Noiraverse/Noira) with [Noice](https://github.com/Noiraverse/Noice), and only works on Windows with an x64 processor so far. The first time, `noir projects` builds it and downloads [SDL 3.4.22](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22), which it draws with. After that it opens without internet.

## Files

- `manager.na`: the list, the pages, and starting games. It needs no window.
- `desk.na` and `projects.na`: the program in its window.
- `art.txt`: the logo, the cat and the icons. `python tools/manager_art.py` makes it.
- `libraries/noice`: a copy of Noice 0.0.13. Change it there first.

## Tests

`cargo test -p noir_cli projects` builds everything and runs `tests.na`. `check.na` works the whole program in a hidden window, with clicks and keys that go through SDL3. A server has no window, so run that one yourself when you change something. The first lines of the file say what it needs.

## What to know

- A game stays open when you close this window. If you close it while a game written in Rust is still being built, the build stops too.
- When a game written in Rust crashes, this program doesn't notice. It only knows about games that end by themselves.
- A game written in Rust may have no picture until you run it from here once.
- Typing in the list searches the names and folders, and Escape shows all games again. It finds `A` with `a`, but not `Ế` with `ế`. Sorted by name, letters with accents at the start come after z.
