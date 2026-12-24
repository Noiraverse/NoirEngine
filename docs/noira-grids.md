# Tiles and boards

Maps that rules read and change, and a number for each cell of a board. Part of [Games in Noira](noira.md), which has the language and a whole game.

## The tiles of a map

`tile` gives the letter that a `Tilemap` has at a place, and `set_tile` puts another one there. Both take places in the world, as `Position` does:

```text
[mine]
Position y=20
Tilemap file=levels/mine.txt tile=10 legend="##5b5470 d#6b4a32 ^#e05a5a" solid="#d" things="o=gem.scene"
Body kind=fixed
```

```
on tick
  if touches_tile(hero, mine, "^v")
    stop(banner, "OUCH")
  let feet = tile(mine, hero.x, hero.y + 8)
  if pressed("dig") and feet == "d"
    set_tile(mine, hero.x, hero.y + 8, ".")
```

- A letter in the `legend` is drawn, and one in `solid` holds bodies. Both follow a changed tile at once. `"."` or any other letter that is in neither is empty.
- Outside the map, `tile` gives `""`, and `set_tile` does nothing.
- With `tile=10`, the middle of the tile at `x` is `x // 10 * 10 + 5`, if the map starts at 0.
- `touches_tile` looks at all tiles under the box of a thing and right beside it, so spikes hurt from every side. It needs no `Body`, and it also finds tiles that nothing stands on, such as water.
- `Touches.thing` is the whole map. To know which tile a hero stands on, ask for the one below, as above.
- A level that starts again has its first tiles again.

**Letters that become things.** `things="o=gem.scene s=slime.scene"` makes a thing from that file in the middle of each such tile, when the map comes in. So a level is drawn in its text file, with its coins and enemies. In rules they are there from `on start` on, as in `for gem in all Gem`. The file needs no `Position`. The letter stays in the map, so `tile` still finds it, and with a color in the `legend` it's drawn under the thing.

`examples/dig` is a small game with all of this: earth to dig, boulders that fall, gems and a gate.

## Boards

A `Board` remembers a number for each cell. Rules ask by column and row, counted from 0 at the top left:

```text
[well]
Position x=120 y=10
Board cols=10 rows=20 outside=9
Tilemap tile=8 legend="1#5ec4e8 2#e8d25e"
```

```
fn is_full(row)
  for col in 0..10
    if cell(well, col, row) == 0
      return false
  return true

on tick
  if pressed("go") and cell(well, 4, 0) == 0
    set_cell(well, 4, 0, 2)
```

| Function | What it does |
|---|---|
| `cell(board, col, row)` | The number in a cell. Outside the board it's what `outside` says, 0 if you leave it out. So the cells beside one can be asked without a check for the edge |
| `set_cell(board, col, row, n)` | Changes it. A cell that isn't on the board stops the game with a message |
| `fill(board, n)` | Puts the same number into every cell |
| `shuffle(board)` | Mixes the cells, for cards, or for pieces that come in any order. The same run always gets the same order |

- Every cell starts with 0. `cells="1 2 3"` gives the first ones another number, row by row.
- A `Tilemap` **without a file** on the same thing draws the board, from its `Position` to the right and down. Its letters are the numbers: 0 to 9 are `0` to `9`, and 10 to 35 are `a` to `z`. One that isn't in the `legend` is empty. `image` and `solid` work too, as with any map.
- The cell under the mouse is `cell(well, (well.Pointer.x - well.x) / 8, (well.Pointer.y - well.y) / 8)`, with a `Pointer` on the board. The part after the dot doesn't matter here.
- With a `Saved` on the same thing, the cells are kept from one run to the next.
- A board with one row is a list that can change, such as an inventory: `Board cols=8 rows=1`.
- What a rule spawns with a `Board` or a `Tilemap` can be used from the next frame on.

To spread over a board, such as over empty fields next to each other, go over it until nothing changes, because rules have no `while`:

```
for round in 0..200
  let changed = false
  for row in 0..20
    for col in 0..10
      if cell(well, col, row) == 0 and (cell(well, col - 1, row) == 1 or cell(well, col, row - 1) == 1)
        set_cell(well, col, row, 1)
        changed = true
  if not changed
    break
```

`examples/blocks` is a small game with falling blocks, on a board of 10 by 20 and with a shuffled bag of pieces.
