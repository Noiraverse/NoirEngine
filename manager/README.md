# The project manager

`noir projects` opens a window with your NoirEngine games. It lists them with a picture, a folder and a date, and it can search, make, import, run and remove them. Removing takes a game off the list and leaves its files alone.

It is written in [Noira](https://github.com/Noiraverse/Noira) with [Noice](https://github.com/Noiraverse/Noice), and works on Windows. Linux and Macs come back when Noice has windows there. The first time, `noir projects` builds it, which takes a few seconds. After that it opens right away.

Noice opens the window through Win32 and draws it with the processor, or with the graphics card through Vulkan when there is much to draw. So the program is one file and needs nothing beside it.

## Files

- `manager.na`: the list, the pages, and starting games. It needs no window.
- `desk.na` and `projects.na`: the program in its window.
- `art.txt`: the logo, the cat and the icons. `python tools/manager_art.py` makes it.

It uses the copy of Noice in [libraries/noice](../libraries/noice).

## Tests

`noira run tests/run.na tool` builds everything and runs `tests.na`. `check.na` works the whole program in a hidden window, with clicks, keys and dropped files that come as messages of Windows. That part needs Windows with a screen, so it only runs with `NOIR_WINDOW=1` set. GitHub does that.

## What to know

- A game stays open when you close this window.
- A game that has its own code in Rust, from before v0.0.356, is in the list but can't be played.
- Typing in the list searches the names and folders, and Escape shows all games again. `duong` finds `Đường` too.
