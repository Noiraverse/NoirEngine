# The project manager

`noir projects` opens a window with your NoirEngine games. It lists them with a picture, a folder and a date, and it can make, import, run and remove them. Removing takes a game off the list and leaves its files alone.

It is written in [Noira](https://github.com/Noiraverse/Noira) with [Noice](https://github.com/Noiraverse/Noice), and only works on Windows with an x64 processor so far. The first time, `noir projects` builds it and downloads [SDL 3.4.22](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22), which it draws with. After that it opens without internet.

## Files

- `manager.na`: the list, the pages, and starting games. It needs no window.
- `desk.na` and `projects.na`: the program in its window.
- `art.txt`: the logo, the cat and the icons. `python tools/manager_art.py` makes it.
- `noice.na`, `pixel.na`, `window.na`, `letters.txt` and `letters-license.txt`: copies from Noice 0.0.9. Change them there first.

## Tests

`cargo test -p noir_cli projects` builds everything and runs `tests.na`. `check.na` works the whole program in a hidden window, with clicks and keys that go through SDL3. A server has no window, so run that one yourself when you change something. The first lines of the file say what it needs.

## What to know

- A game stays open when you close this window. If you close it while a game written in Rust is still being built, the build stops too.
- When a game written in Rust crashes, this program doesn't notice. It only knows about games that end by themselves.
- A game written in Rust may have no picture until you run it from here once.
- Noira doesn't give memory back yet. Each frame keeps about 10 KB, so the program only draws when something happens.
- There is no search, no sorting and no cursor inside a text box yet. You type and delete at the end.
