# Levels, saves and music

What makes a game longer than one screen. Part of [Games in Noira](noira.md), which has the language and a whole game.

## Levels

Each level is a scene file, such as `levels/two.scene`. One thing in `main.scene` gets `Levels` and `Keep`:

```text
[game]
Levels
Keep
```

Rules set `next` to go somewhere else at the end of the frame:

```
on tick
  if count(all Coin) == 0
    game.Levels.next = "levels/two.scene"
  if pressed("again")
    game.Levels.next = game.Levels.now
```

- Everything goes away with its level, except what has a `Keep`, such as the score. If the new level has something with the same id, the one with `Keep` stays.
- `now` is the level that is being played, and starts as `main.scene`. Setting `next` to it starts the level again.
- `began` is true in the first frame of each level. `on start` runs only once in the whole game.
- Rules know things by the ids in `main.scene`. If they use `hero`, each level needs a `[hero]`, unless the hero has a `Keep`. Reach everything else with a loop, such as `for enemy in all Enemy`.
- With a `Fade` beside `Levels`, the screen goes dark before the next level and comes back in it. `Fade seconds=0.4 color=#000000` are its fields, and each half takes that long. The old level stands still meanwhile, and rules wait too. `frame()` goes on counting, so use a `Timer` and not `if frame() == 300` for what has to happen in a level. A scene with `dark=1` begins with a fade.
- Each level has its own `clear`, `view` and `gravity` line. Without one it gets the usual value and not the one of `main.scene`. Keys and the window are those of `main.scene`.
- Name levels from the folder of `main.scene`. A level's own images and tilemaps are looked up from the level's folder.

## Best scores and saved progress

`Saved` keeps a thing's own components from one run of the game to the next:

```text
[best]
Position x=280 y=12
Text text="BEST 0"
Counter label="BEST "
Saved
[score]
Position x=160 y=12
Text text="SCORE 0"
Counter label="SCORE "
[progress]
Progress
Saved
```

```
component Progress level=1 coins=0

on tick
  if pressed("coin")
    progress.coins += 1
    add(score, 10)
  if score.Counter.value > best.Counter.value
    set(best, score.Counter.value)
```

- It keeps every field of the components that you declared, the number in a `Counter`, the cells of a `Board`, `Volumes`, and whether a `Screen` is full. Everything else, such as `Position`, starts as the scene says. A field that refers to a thing isn't kept.
- What was saved is there right from the start, also in `on start`. In a level that comes later, it's there from the first `on tick`. There's nothing to call: each change is saved by itself.
- To start afresh, set the fields back in your rules.
- The thing needs an id, such as `[best]`, because that's how it's found again.
- In a window it's kept in `saved.txt` beside `main.scene`, in a browser in its storage, under the folder of the page and the title of the window. When you change either, players start fresh. Delete the file to forget everything. When the file is damaged, the game starts fresh and keeps it as `saved.damaged.txt`. An export doesn't include it.
- `noir run --headless` starts afresh each time, so that it always gives the same results. To test saving, add `--saved test.txt` and run it twice.
- A recording has what was saved in it, so `--saved` doesn't go with `--replay`. To test how a game starts with a best score of 40, write the line `saved best Counter value=40` into the recording, below `checkpoint_every`.

`examples/climb` keeps the best score.

## Things from a file

Describe an enemy once, in a scene file of its own, and use it anywhere with `Prefab`. In rules:

```
let enemy = spawn
  Position x=200 y=40
  Prefab file="slime.scene"
```

and in a scene or level:

```text
[slime1]
Position x=120 y=163
Prefab file=slime.scene
```

- It gets all components of the first thing in the file, except those that it has already. So `Position` says where it goes, and a `Slime hp=20` beside it replaces the whole `Slime` of the file.
- With an id in `main.scene`, rules can name it and what the file gives it, as in `slime1.hp`.
- Other things in the file come along. With `Parent of=slime`, they stay attached to it.
- The file's components are there right after the rules that spawned it. To change them in the spawn itself, write the component there.

`noir check` reads the levels and files that the rules name, and says what is wrong in them. It finds names such as `f"levels/{n}.scene"` too. `examples/coins` has two levels made of such files.

## Music and volume

`play("coin", 0.4)` plays a sound once. Music is a component that says what plays now, over and over:

```text
[game]
Music sound=day volume=0.5
Volumes
Keep
```

```
on tick
  if game.Levels.began
    game.Music.sound = "night"
  if hero.x > 300
    game.Music.sound = ""
  if pressed("mute")
    game.Volumes.all = 1 - game.Volumes.all
```

- `day` is `sounds/day.ogg` or `sounds/day.wav` beside `main.scene`.
- When `sound` changes, the old track fades out while the new one fades in. An empty one ends the music. Setting the track that already plays changes nothing.
- `fade` is how many seconds that takes, 1 if you leave it out. A new `volume` is reached at the same speed. With `fade=0`, both happen at once.
- `Volumes` has `all`, `music` and `sounds`, each from 0 to 1, for a settings menu.
- With `Keep`, the music goes on through a change of level.
