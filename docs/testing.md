# How the engine is tested

```sh
noira run tests/run.na                  # everything, in about a minute
noira run tests/run.na games            # one part
```

Start it in the folder of the repository, with the path of Noira's compiler in the environment variable `NOIRA`. GitHub does the same on Windows for each push, and on Linux for pull requests, every Monday and by hand.

| Part | What it checks |
|---|---|
| `docs` | Links and pictures in the docs are there, and [noira.md](noira.md) names every function that rules have |
| `rules` | What rules print, and which mistakes are found in broken ones. The files in `tests/rules/tests/all` say what is expected. 100 random games have to do the same with and without the compiler's fast loops |
| `games` | The recordings of the examples, and of the small games in `tests/games`, each of which tests one thing. Every hash of the state has to be the one in the recording, or, where a recording has goals, they have to be reached |
| `tool` | `noir` makes, checks, plays, tests and exports a game, and says what is wrong when something is. The project manager is built and tested without its window. With `NOIR_WINDOW=1` its window is too, which needs Windows with a screen |

A changed message or hash fails them. After a change that you want, look at what the test printed and correct the file. A recording is made again with `noir run --headless --scene GAME --replay FILE --record FILE`.

Some of the games in `tests/games`:

- `odd` has very small and very large numbers, quotes, and things that come and go.
- `rooms`, `fades`, `menus` and `keeps` have levels, fades, menus and saves.
- `heaps`, `bodies`, `hinges`, `strolls` and `sleeps` have physics: piles, joints, characters on stairs and lifts, and things that lie still.
- `ways` and `seekers` look for a way, in 2D and 3D.
- `sparks` has particles and animations by name.

What a window shows isn't compared by itself yet. `tests/pictures` has screenshots of the sample games from v0.0.334, to put next to new ones.

`lights.hlsl` is the shader of the 2D lights. Its first lines say how to make the two `.spv` files again after a change.
