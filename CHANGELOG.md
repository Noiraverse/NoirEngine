# Changelog

Each release of NoirEngine, newest first. Every commit to main is a release, and its message is the entry.

## v0.0.373

- The roadmap says that work on NoirEngine has paused, and what is still to measure. The page of the benchmark has the newest numbers, and the known issues are up to date.

## v0.0.372

- A game with thousands of things needs much less memory when it ends, and at each checkpoint of a recording. The hash of its state used to be made from one long text of all things. Now each line goes into the hash at once, and nothing keeps it. On a Ryzen 7 with an RTX 4070 Ti SUPER, that text took 20,000 bouncing squares from 79 to 128 MB just before the end. The hashes stay the same.

## v0.0.371

- A game with many sprites is prepared for the graphics card before its first frame, not after it. That frame takes about 2 MB less memory with 20,000 sprites.
- `noir` contains Noice 0.1.34.

## v0.0.370

- `noir` contains Noira 0.3.21. After a change in the rules, a game starts sooner because building it takes 15 to 20% less time and a third less memory.

## v0.0.369

- `noir` contains Noice 0.1.31. Each corner of a sprite hands less to the graphics card's next step, which should help games with thousands of sprites on slow graphics cards. All sample pictures stay the same.

## v0.0.368

- Games with many solid 3D bodies need less time for each step. A pile of boxes takes about a quarter less time here, and every body still ends up in exactly the same place.
- Games with thousands of things need a little less memory. The horde with 12,500 things went from 18.3 to 16.3 MB without a window.
- `noir` contains Noira 0.3.20.

## v0.0.367

- Drawing thousands of sprites that are plain boxes takes the processor about 30% less time.
- `noir` contains Noice 0.1.29.

## v0.0.366

- `noir` contains Noice 0.1.27, which draws the frames of widgets in one step on the graphics card. All sample pictures stay the same.

## v0.0.365

- A game that has 150 sprites or more in its first frame is drawn by the graphics card from that frame on. Before, the processor drew it for the first part of a second, with longer frames, and then the game stood still for a moment while the card started. The window of such a game opens about 0.2 seconds later. Smaller games start as before.
- `noir` contains Noice 0.1.19.

## v0.0.364

- `noir run --headless` and `noir test` start a game sooner after a change on Windows. Windows holds back every program that is new on the disk for about a third of a second. The game is a library now, and `noir` plays it itself.
- `noir` contains Noira 0.3.19, which builds a changed game in about a quarter less time.
- `noir` contains Noice 0.1.16. A window that has a lot to draw moves to the graphics card about 0.2 seconds sooner.

## v0.0.363

- Games with thousands of things need less memory. A game keeps no room for components it never uses, and lists that grow large leave no old copies behind. Without a window, the horde with 12,500 things went from 26 to 18 MB here, and 20,000 bouncing squares from 18 to 13 MB.
- Searching for what is near takes about 3% less time in the horde.
- A fresh clone on Windows no longer shows some of the tests' pictures and models as changed.

## v0.0.362

- Physics in 2D takes about 40% less time per frame for a pyramid of 210 boxes, and 35% less for 500 balls between two walls. Touching bodies are pushed apart 8 pairs at a time, and a body that is fixed or asleep is only looked at when something about it changed. Every game plays exactly as before, so replays still fit.
- Joints in 3D take about 35% less time.
- With 10,000 moving things, a frame takes about 10% less.
- `noir` contains Noira 0.3.17. After a change in the rules, the game is built again in about half the time.

## v0.0.361

- On Windows, two `noir` that built different games at the same moment could mix them up, so that a game got the program of another one, or none at all. Each has a folder for itself now. The tests build many games at once, and this is why some of them failed now and then on Windows.

## v0.0.360

- A game needs no more memory the longer it runs. Since v0.0.356, lists and texts that rules made, boards, and scenes with levels took a bit more in every frame: about 6 KB in `blocks` and 1 KB in `coins`. In 100,000 frames without a window, no sample goes above 14 MB now, where `blocks` took 600 MB.
- `blocks` plays about twice as fast, because its board no longer makes a text for each cell in each frame.
- Drawing thousands of sprites that are plain boxes takes about 40% less time on the processor.
- Sorting many things with `Layer` takes a number of steps that grows with n log n, where it grew with n squared.
- `noir` contains Noira 0.3.13, which makes it 15% smaller. A change in the rules shows about a quarter sooner.

## v0.0.359

- Frames in 3D take about a quarter less time, and are faster than in the last version with Rust. Without `Post`, the scene is drawn straight into the window, where it went through two more full-screen steps before. On the Intel graphics of a PC at 1920 by 1080, `kart` went from 3.39 to 2.72 ms, `shards` from 1.73 to 1.17 ms and `range` from 2.40 to 1.81 ms.
- The sun's shadow maps only get what throws a shadow that the camera can see.
- Piles of boxes take less time, with the same results to the last bit: about 40% less in 2D and 20% less in 3D.
- The hash of the state, which replays and checkpoints use, takes about a third of the time.
- `noir run` writes its result file for a game with a mistake too. The project manager waited forever for it.
- `NOIR_BENCH_STATS=passes` says how long the graphics card takes for each step of a frame.
- `noir` contains Noira 0.3.12.

## v0.0.358

- When you save the rules of a game, `noir run` goes on with the new ones. Things stay where they are, and counters keep their values. After a change in a scene or in the fields of a component, the game starts again.
- Pong shows a change in its rules in about a tenth of the time. Only the rules are built again, and the window is a program that every game uses. The first game after an update still takes a few seconds, because that program is built then.
- `noir` contains Noira 0.3.11. An exported game is still one program, and plays and looks the same as before.

## v0.0.357

- The README and the docs describe the engine in Noira: what works, what is gone for now, and how to build and test it.
- `noir` contains Noira 0.3.10, which builds a game with a window about three times as fast as 0.3.8.
- GitHub builds that version of Noira from its source, and `noira.txt` says what has to come out.
- `bench/engine` measures the memory of the game itself, and how long a change in the rules takes to show in a window.

## v0.0.356

- NoirEngine has no Rust in it any more. The engine, the tool `noir` and the tests are written in Noira, and Noice opens the window and draws. The last version with Rust is v0.0.355, and git keeps it.
- `noir` is one file of about 7 MB, where it was 24 MB. It has the compiler of Noira inside, so it downloads nothing.
- `noir run`, `new`, `check`, `test`, `fix`, `export`, `projects` and `licenses` work as before. A game that is exported is one program with its files next to it.
- When a file of a running game changes, `noir run` builds the game again and starts it from the beginning. Before, the game went on where it was.
- These are gone for now: exports for the web and Android, `noir mcp`, `noir exam`, games for two over the network, and `--control`, `--profile` and `--debug`.
- Games with their own code in Rust need v0.0.355 or older. The project manager says so when it finds one.
- Physics isn't Rapier any more. Things land in slightly other places, so recordings of older versions can end differently. The winning runs of Coins and Beacon were recorded again. All other recordings of the sample games still reach their goals.
- `noira run tests/run.na` runs all tests, and `noira run engine/build.na` builds `noir`.

## v0.0.355

- 3D models from .glb and .gltf files work without the Rust engine, with their animations by bones and by shapes, their pictures for color, holes and glass. `examples/slimes` can be won and lost with the recordings from before, and it looks the same. Pictures for bumps, metal and glow don't count there yet.
- `Clips` also play the animations of a model there, at the same frame as in the Rust engine.
- `bench/engine` measures a version of the engine through its tool, to compare two of them. The results of the Rust engine on an Intel Core i7-14700K are next to it.

## v0.0.354

- `examples/crypt` can be won without the Rust engine, and so can any game with a map from the editor Tiled: layers, objects that become prefabs, turned tiles, and pictures of the tiles.
- A `Tilemap` with an `image` shows the pictures of its tiles there.
- `Clips` and `Emitter` work there. Animations change at the same frame as in the Rust engine, and it throws the same number of particles.
- Where no scene sets a color with `clear`, the window has the same dark background as with the Rust engine. It was black.
- A program with things that have a `Parent` can be built for Windows again. v0.0.353 stopped with a mistake about two functions with the same name.
- The new test game `sparks` has particles and animations by name. `crypt` is in the test too.

## v0.0.353

- `Parent` works in games without the Rust engine, in 2D and in 3D. Everything ends up exactly where the Rust engine puts it, also with chains of parents, tweens on them, and prefabs with parts of their own.
- A `Walker` with a `Seek` finds its way there: around walls, up ramps and stairs, and through a door as soon as it opens. When nothing leads to its target, it goes as near as it can.
- `examples/character` runs there.
- Two new test games: `crews` has things that are attached to others, and `seekers` has characters that look for a way.

## v0.0.352

- Games without the Rust engine need no more memory the longer they run. The physics in 3D took about 7 KB more with each frame, or 1.4 GB in an hour, and up to 0.5 KB in 2D. Joints in 3D took 200 KB with each frame. Six games with physics now need 14 MB after 600 frames and after 6,000.

## v0.0.351

- `Joint3d` works in games without the Rust engine: hinges, ball joints, sliders and welds, with limits on hinges and sliders. A pendulum is within 0.002 of where the Rust engine has it after ten seconds. A rope of three links is in another place after a few swings.
- A capsule that a rule spawns without a size is as large as a person there, as in the Rust engine. Before, it was as large as the usual ball.
- The new test game `hinges` has a door, pendulums, a drawer, a rope that tears, a cart, and things that hang from a lift.

## v0.0.350

- In the window of a game without the Rust engine, a `Mouse` holds the mouse and turns the camera, as in `examples/range`. Escape gives the mouse back to the player, and so does going to another window. The next click gives it to the game again and does nothing else. This needs Noice v0.1.3.

## v0.0.349

- `Walker` works in games without the Rust engine. Its characters climb steps and slopes, slide along walls, jump, stay under roofs, ride on lifts and turntables, and push loose bodies. `Tween` moves, turns and scales things in 3D there too.
- `examples/shards` can be won there. The recorded keys that win it with the Rust engine also win it there, and the player ends up about 0.001 away.
- On stairs, a character keeps more of its speed than with the Rust engine. After three steps it is 0.23 ahead.
- The new test game `strolls` has characters on stairs, slopes and lifts, in corners and under a roof.

## v0.0.348

- Games without the Rust engine have 3D physics, written in Noira: boxes, balls and capsules that fall, stack, bounce and sleep, kinematic bodies that push them, sensors, `Velocity3d`, and `Touches`, `Ray` and `Sight` in 3D. As in 2D, bodies end up in slightly different places than with the Rust engine, so a recording of a game with falling bodies only fits the engine that made it.
- 1,000 boxes that fall on a pile take 0.28 s for 60 frames and 1.4 s for 600. The Rust engine takes 0.22 s and 0.5 s.
- `Mouse` works there in recordings, and `examples/range` plays its recording to the end. In a window, the mouse isn't held yet, so it doesn't turn the camera.
- `Walker` and `Joint3d` aren't there yet.

## v0.0.347

- Games without the Rust engine can have 3D now: `Transform`, `Scale`, `Camera3d`, `Mesh` with cubes, planes and balls, `Lod`, `Sun`, `Light`, `Sky` and `Post`. The sun and the lamps cast shadows there too. `Orbit` and `FirstPerson` move the camera with keys, but not yet with the mouse.
- The first picture of `examples/scene3d` differs from the Rust engine's by more than 3 of 255 in 4 of its 230,400 dots. The new test game `orbits` has the same states in both.
- Such a game doesn't build yet when a `Mesh`, `Lod` or `Sky` has a `file`.

## v0.0.346

- In games without the Rust engine, bodies sleep once everything that they lean on has been slow for a second and lies on something fixed. They wake up when something new touches them, or when what they lie on moves, changes or goes away. 1,000 boxes that fall on a pile and stay there take about 1.3 s for 1,800 frames, instead of 4.1 s. The Rust engine takes 0.4 s.
- When a rule changes a tile there, what lay on it falls in the same frame, as in the Rust engine. Before, it fell one frame later.
- Recordings of those games in which a body comes to rest have other states now. The tests have new ones for `climb` and `bodies`, and the new test game `sleeps` wakes piles in nine ways.

## v0.0.345

- 2D lights work in games without the Rust engine: `Light2d`, `Lighting2d` and `Shadow`. The graphics card draws them. The first picture of `examples/lights` is almost the same as the Rust engine's: 110 of its 230,400 dots differ by more than 3 of 255.
- `Screen` makes the window full there, and so does `window fullscreen=true` in the scene.
- `change_key` and `usual_keys` work there. The player's keys are kept in `bindings.txt` beside the program.
- `Saved` works there and writes `saved.txt` beside the program, in the format that the Rust engine reads and writes. A board that ends in zeros comes back too. The Rust engine leaves those zeros out of the file and then doesn't take the board back, because it looks too short.
- With `--saved FILE`, such a game also keeps things without a window, for tests.

## v0.0.344

- Games without the Rust engine can have a window now, on Windows. [Noice](https://github.com/Noiraverse/Noice) opens it, draws sprites, tiles, texts, lines, rings, pictures and fades, and plays sounds and music. The keys, the mouse and menus with buttons, sliders, lists and text fields work there too. [How to build one](docs/testing.md#games-without-the-rust-engine).
- 2D physics is written in Noira for those games: boxes, balls, bounces, joints, tile maps, platforms to jump through, groups, lifts, rays and eyes. `pong`, `breakout`, `climb` and `sneak` play their recordings to the end without the Rust engine.
- Things land in slightly different places than with the Rust engine's physics, so a recording of a game with bodies only fits the engine that made it. The tests have new ones for those four games.
- 1,000 boxes that fall on a pile take 107 ms for the first 60 frames, and 150 ms with the Rust engine. Once they rest, it's the other way round: 600 frames take about 1.4 s, and 0.37 s with the Rust engine, which lets resting boxes sleep.
- Those games don't have 2D lights, a full screen, particles, keys that the player changes, or 3D yet, and `Saved` isn't written to a file. `noir` still plays every game with the Rust engine.
- Rules are built with Noira 0.3.8 instead of 0.3.0. Recordings play as before.

## v0.0.343

- `Levels`, `Keep`, `Prefab` and maps with `things` work in games without the Rust engine. The sample game `dig` plays there, and a new test game goes through three levels with prefabs inside prefabs. Every state is the same as in the Rust engine. `Fade` isn't there yet.

## v0.0.342

- In games without the Rust engine, a thing with both `Clamp` and `Always` stays within its limits while `Time` is slow. In the Rust engine it flies off and its position ends as NaN. That stays so, and a recording of such a game has other states in the two. No sample game is one.

## v0.0.341

- `Camera2d`, `Image`, `Animation`, `Paragraph`, `Anchor`, `Margin`, `Line` and `Ring` work in games without the Rust engine, with the same states. Nothing is drawn there yet.
- Those games stop at the line of a rule that gives a `Time`, `Timer`, `Tween` or `Paragraph` a value that it doesn't take, with the same words as in the Rust engine.
- An `Angle` that a scene gives in whole degrees was 0 in those games.

## v0.0.340

- `Time`, `Timer`, `Tween` and `Always` work in games without the Rust engine. Two new test games end in the same states as in the Rust engine. One changes the speed of time while many timers and tweens play, and the other searches among things that tweens turn.

## v0.0.339

- Two more sample games play without the Rust engine and reach the states of their recordings: `blocks`, which has a board of cells, and `aim`, which turns to the mouse or a gamepad stick.
- What a game keeps with `Saved` isn't written to a file there yet, because those games have no window either.

## v0.0.338

- A fifth sample game, `towers`, plays without the Rust engine and reaches the same 46 states as its recording. For that, such games now know maps of tiles, the mouse, the order in which things are drawn, and things that find their way around walls with `Seek`. Maps from Tiled and maps that make things don't work there yet.
- A game built with `--alone` that has a component which only the Rust engine knows doesn't build, and says which one it is. Before, it built with a note and would have played differently.

## v0.0.337

- The test of games without the Rust engine tells `noirengine` where the compiler is, so it also runs on GitHub.

## v0.0.336

- The first part of an engine without Rust: four of the sample games, `asteroids`, `flappy`, `frogger` and `runner`, can be built as programs that are all Noira. They play the recordings of the same games in Rust, and all 38 checkpoints have the same state hash. They have no window or sound yet, and only know the eight components that these games use, so games with physics, tiles or 3D don't build this way.
- `noir` still plays every game with the Rust engine, as before. The programs come from `noirengine`, with `build GAME --alone --out FILE`, and `crates/noir_rules/tests/alone` checks them on every push.

## v0.0.335

- `noir projects` no longer uses SDL. Its window comes from [Noice](https://github.com/Noiraverse/Noice) 0.1.0, which opens it through Win32 and draws it with the processor or Vulkan. So nothing is downloaded for it, and there is no `SDL3.dll` beside it. The list of games stays as it was.
- `noir projects` only works on Windows for now, because Noice has no windows on Linux and Macs yet. It never got far there: on Linux, only its tests without a window had run.
- On an i7-14700K, that window shows in 17 ms instead of 115, and takes 22 MB of memory of its own instead of 69. The first `noir projects` after an update takes longer, because it builds the program: 7 seconds instead of 0.1.
- Rules are built with Noira 0.3.0 instead of 0.2.22. Recordings play as before. Games run as fast as before: a whole frame of `chase` takes 0.54 ms and one of `horde` 0.49, both within 1% of 0.0.334, in a 1920 x 1080 window with the processor's own Intel UHD 770.

## v0.0.334

- The test that prints the slowest frames can measure a window's way of drawing by itself, with `NOIR_AHEAD=1`, or only drawing without preparing anything, with `NOIR_AHEAD=0`. It also says which frame was the slowest. The 35 ms that were left when 100 numbers change were the first frame reading the font file, which windows read before.

## v0.0.333

- The checks on GitHub pass with Rust 1.101, which came out this week and wants tests at the end of a file.

## v0.0.332

- A window doesn't wait anymore when something shows for the first time. While the game plays, two other threads read the fonts, images and models in its folder and compile the shaders that they need. On our test computer, which has no graphics card, a first image of 512 x 512 took 53 ms, a first model 27 and the first post effects 37. Now each takes about 1 ms or less. The first frame of the game is still complete.
- Something that isn't ready in time shows a few frames later. That can happen to a new level's sky, and to images or models past the first 256 MB of each.
- In a browser, all of that happens before the first frame, with 64 MB of each. Browsers give the game no other threads.
- `noir run` doesn't read a level's images and fonts again each time the game goes to that level, unless one was saved since.
- `cargo test --release -p noir_render --test hitches -- --ignored --nocapture` prints how long the slowest frame takes when text, images and 3D things are new.

## v0.0.331

- Text in a TrueType or OpenType font no longer holds up the game when it grows, shrinks or the camera zooms. Every new size made new pictures of all its letters, and when they ran out of room, everything went to the graphics card again. On our test computer, the slowest frame of a zoom took 133 ms and now takes 0.7. While letters change their size, a window draws them from a few larger pictures, a little softer. They are sharp again within half a second of keeping a size. Screenshots and runs without a window are as sharp as before in every frame.
- An image that shows for the first time goes into the room that is left, instead of sending all images to the graphics card again.

## v0.0.330

- The tests on GitHub no longer crash on Linux. Debug builds give names to what they put on the graphics card, and Ubuntu's Vulkan loader 1.4.341 can crash while a name is given and another test closes its device. Release builds give no names.

## v0.0.329

- A web game says so when the browser has neither WebGL 2 nor WebGPU. The page stayed black.

## v0.0.328

- 3D games start again in browsers that have WebGL and no WebGPU. They had stopped before the first frame since v0.0.281, when lamps began to cast shadows.

## v0.0.327

- The [known issues](docs/known-issues.md) have two more: folders of a game whose names begin with `dist`, and held keys in web games.

## v0.0.326

- The [known issues](docs/known-issues.md) list what a review of v0.0.267 found and what is still open.

## v0.0.325

- Many things with a `Seek` take turns looking for a way in 2D. They all looked in the same frame, so a game with many of them stuttered every 15 frames. With 50 on a map of 100 x 100 tiles, the slowest frame after the first went from 8.4 ms to 2.0. In a recording from before, seekers can go a little differently.

## v0.0.324

- An action with two keys, such as `bind right D Right`, goes on until the player lets go of the last one. Letting go of the first stopped it, so a hero stood still although a key was down. A second key for an action that is held already is no new press either. The same goes for a gamepad, touch controls and taps over the control channel.
- A window that loses the focus lets go of every key and mouse button.

## v0.0.323

- `noir export` refuses a folder where it would lose files, before it touches anything: the game's own folder, one around it, one inside it other than `dist`, `build` and `target`, and another game's. It looks through links and `..` first. An export into the game's own folder deleted `main.scene`, and one into a folder inside it copied itself over and over.

## v0.0.322

- `int(...)` takes every number in rules. 0 divided by 0 ended the game without a word, and stops it with a message now. A number that is too large, such as 1 divided by 0, becomes the largest one that fits.

## v0.0.321

- A block that presses a `Walker` against a wall no longer puts it behind the wall. It stays where it is until there is room again.

## v0.0.320

- Debug builds stopped with an overflow when a 2D light stood near a tilemap that casts shadows. Release builds never did.
- Two tests used the same folder, and one could delete it while the other was still running.

## v0.0.319

- `usual_keys()` in rules gives every action the keys of the scene again. The settings of `beacon` offer it, because a key that was picked for jumping was gone from walking for good.
- A `Saved` beside a `Screen` remembers the full screen for the next start.

## v0.0.318

- A damaged `bindings.txt` doesn't stop a game from starting any more. The lines that can't be read are left out, and those actions have the scene's keys. The file is written as safely as `saved.txt` now.

## v0.0.317

- A `Walker` no longer falls through the floor when a lift comes down on it, or when it starts in a block that rests on the floor. That was new in v0.0.310.

## v0.0.316

- New sample game `beacon`: carry a flame up three towers. It has a title menu, settings for the sound, the keys and the full screen, saved progress, a pause and an end, so it shows how the parts of a whole game fit together.

## v0.0.315

- Picking a new key no longer takes the gamepad's buttons from an action, and picking a gamepad button leaves the keys.
- Escape cancels picking a key in every game. In one with `bind menu Escape`, it became the new key for `jump`, and the player couldn't open the menu again.

## v0.0.314

- `Pages` and `Page` show one page of a menu at a time, such as the title, the settings or the pause. Rules set `game.Pages.now = "settings"`, where they had to hide and show each button before.

## v0.0.313

- When rules name a thing that is only in a level, `noir check` says so and shows the loop that reaches it. It used to say that there's no such thing.

## v0.0.312

- Buttons, sliders, lists and fields can have an `Anchor`. They then stay on the screen, over everything, and the mouse finds them there, so a level whose camera moves can have a pause menu. `Pointer.over` works for things with an `Anchor` too.

## v0.0.311

- `Touches.hit` says how fast two things came together, in the frame in which they meet, so that a long fall can hurt. Games with `Touches` have other hashes in those frames.

## v0.0.310

- A `Walker` that starts inside a wall, or that a wall moves into, goes to the nearest free place. Before, it was stuck and sank into the floor.

## v0.0.309

- A `Tilemap` reads maps from the editor Tiled (`.tmx`), with their layers, pictures, turned tiles and objects. The class of a tile is the letter that rules see, or the file of the thing that it becomes.
- `noir check` knows what a thing in `main.scene` with an id gets from its `Prefab`, so rules can write `boss.hp`. Before, it called that a mistake.
- An edited map of the main scene comes in while the game runs, as levels do.
- `examples/crypt` is a small game with a map from Tiled, a sword, skulls, a key and a door.

## v0.0.308

- `Line` draws a line from a thing, and `Ring` a circle, a disc or a part of one, for ranges, beams and how long something still takes.

## v0.0.307

- A saved file only brings back what the game saves. It could also change how large a `Board` or a `Field` is, which could end the game.
- The cells of a `Board` are saved with its width. When the board has another shape now, it starts as the scene says, and no cell lands in the wrong place.
- Backspace in a `Field` takes a whole letter, with its accents, and a joined emoji at once.
- A very long `Ray` has a `distance` that is a number.

## v0.0.306

- Animations have names: `Clips list="idle=0-1/30 run=2-5/6 hit=8-10/5!" play=idle`. Rules set `play`, and `done` says when one that plays only once is over. It works for sprite sheets and for 3D models.
- `overlap`, `touching` and `touches_tile` work for a thing whose picture is mirrored by a negative `w` or `h`. It never touched anything.
- `noir check` says when a model has no animation of that name, and which ones it has.

## v0.0.305

- Rules can end the game with `quit()`, and let the player pick another key with `change_key("jump")`. `<key jump>` in a text shows which key it is now.
- `Screen full=true` fills the whole screen, and rules can switch it.
- `Mouse` holds the mouse for a game that looks around with it, and turns a `FirstPerson` or `Orbit` camera. Escape and leaving the window always free the mouse. Recordings, tests and scripts never take the mouse or the whole screen. The control channel has `look`, and MCP `noir_look`.
- A new sample game, `examples/range`: a shooting range with a menu for all of this.

## v0.0.304

- `Ray` is a straight line that ends at the first thing it meets, for lasers, shots and a look at what is ahead. It says which thing that is, how far away and where.
- `Sight` says whether one thing sees another: near enough, in front of it, and with nothing in between. Both work in 2D and 3D, and rules only read them.
- A new sample game, `examples/sneak`: get past a laser and a guard to the door.

## v0.0.303

- Rules can ask with `touches_tile(hero, map, "^v")` whether a thing touches a tile with one of these letters.

## v0.0.302

- A hero with `fixed_rotation=true` that lands on something lighter stays on it. It was thrown up again.
- `Touches.below`, `above`, `left` and `right` end in the frame of a jump, and not one frame later. In the frame where a touch begins they always count.
- When rules use an id that a level doesn't have, the message names it.
- The docs show how to jump on an enemy.

## v0.0.301

- Text can have several lines that wrap: a `Paragraph` with a `width` breaks between words, aligns left, center or right, and can write the text letter by letter.
- Players can type: a `Field` takes letters from the keyboard, with accents too, and `Saved` keeps them. Replays record what was typed. The control channel has `type`, and MCP `noir_type`.
- A new sample game, `examples/story`: a tale with choices and the player's name in it.

## v0.0.300

- `nearest(all Enemy, hero)` gives rules the thing that is closest, or nothing. `nearest(all Enemy, hero, 80)` only looks that far. It works in 2D and 3D.
- A new sample game, `examples/towers`: build towers along a road, and each shoots at the nearest slime.

## v0.0.299

- Rules can ask for the tile at a place with `tile(map, x, y)`, and change it with `set_tile(map, x, y, "#")`. What is drawn and what is solid follows.
- Letters in a map can become things: `things="o=coin.scene"` in a `Tilemap` makes a coin in the middle of each `o`.
- A `Board` remembers a number for each cell. Rules use it with `cell`, `set_cell`, `fill` and `shuffle`, a `Tilemap` without a file draws it, and `Saved` keeps it. A board with one row is a list that can change.
- Two new sample games: `examples/dig` and `examples/blocks`.
- `noir check` knows that a file which makes a thing in 2D may leave its `Position` out.

## v0.0.298

- `\n` in a text starts a new line. It drew a box, although the guide for games in Noira said otherwise.

## v0.0.297

- The license texts of exports and of `noir licenses` name NoirEngine and Noira too. Noira's runtime is part of every game with rules.

## v0.0.296

- Large 3D scenes in which a few things move are faster. With 100,000 cubes and one that moves, the rules take 0.3 ms a step instead of 1.3, and collecting what to draw takes 0.03 ms instead of 0.65. A frame in which nothing changed uses its draw calls again.
- A thing that flies into view or out of it, or changes its color, no longer has the engine look at all others.
- Rust code can ask `World::changed_since` which things have another value of a component.

## v0.0.295

- Games with rules start fast with very many things in their scene. With 100,000, the start took minutes, and it takes about a second now. A step is faster in them, too.

## v0.0.294

- `noir export` puts the licenses of the libraries inside a game beside it, as `engine-licenses.txt`, and `noir licenses` prints them. Keep the file when you give a game to others.

## v0.0.293

- A fuller sample game, examples/slimes: a 3D keep in three levels with slimes that find their way to you, animated models, gates, a menu and a saved best time.
- `noir check` finds mistakes in prefabs that a level uses. It said `ok` before, and the game stopped when it got to that level.
- Rules can use everything that a thing in a level has, also when its prefab gives it only a part. `noir check` said that it "never has a `Transform`".
- `distance` between a thing in 3D and one that a function is given works.
- A `Walker` with a `Seek` doesn't listen to the player's keys while its `target` is empty either, so a guard that waits stands still.

## v0.0.292

- Compressed models load: Draco, meshoptimizer (`EXT_meshopt_compression`) and KTX2 textures.
- `noir check` opens each model that the scenes use. It lists those that can't be drawn, and pictures in them that can't be read. In the game, a model that is drawn without a picture says so.
- `query` and `step` with `watch` give a text such as "007" back as it is, not as the number 7.

## v0.0.291

- Models whose shape changes (morph targets) play: faces, flags, squash and stretch. Add a `Skeleton`, as for any other animation.
- Curved animations (`CUBICSPLINE`) play as curves. They went in straight lines from key to key before.

## v0.0.290

- `Seek` finds its way in 3D: put it on a `Walker`, and it goes around walls and up ramps and stairs to its target. `noir check` says when the `Walker` is missing. examples/character has a ball that follows you.
- `for enemy in Enemy` in rules says to write `all Enemy`.

## v0.0.289

- 2D lights cast shadows: give walls, crates or characters a `Shadow`. A tilemap does it with its `solid` tiles. Nothing changes in games without one.

## v0.0.288

- The docs for games in Noira start with one short page: the language, the scene format and a whole small game. The rest is in five parts, listed by task. An AI that writes a small game reads about 4,000 tokens now, where it was about 12,000.

## v0.0.287

- `step` on the control channel returns any component with `"watch":["score.Counter"]`, so a bot that plays a 3D game or reads a score needs one request per frame. The MCP server's `noir_step` takes `watch` too.

## v0.0.286

- Cut-out parts of a model, such as leaves and fences, cast a shadow with the same holes. It was the shadow of their whole shape before.

## v0.0.285

- New sample game: `examples/lantern`, a dark cellar with a menu, two levels, ghosts, lamps with shadows and a saved best. It was written from the docs alone, and what got in the way is fixed here.
- `Sun` has a `color` and an `intensity`, so a night can be blue, and a cellar has no sun at all with `intensity=0`.
- `Mesh lit=false` shows a mesh in its plain color in the dark too. A lamp looked dark itself, because its light sits in its middle.
- `noir check` says when a thing with a `Parent` also has a place of its own in the scene, which does nothing. It also reads levels that rules name with a value, such as `f"levels/{n}.scene"`.
- A recording can wait for the end of a game with `wait over()`, and `goal over()` checks it.
- In Rust, `Sun` and `Mesh` have these new fields, so code that names every field of one needs them too.
- For a thing in 3D with a `Scale`, the message about `thing.x` points to `Transform` and no longer to `Scale`.

## v0.0.284

- **Existing 2D games change a little.** Things that rest on or bounce off each other end in slightly different places, so recordings of games with a 2D `Body` can play differently. Those of the sample games are recorded again.
- 2D stacks sink about half as much: 10 boxes lose 1.1% of their height instead of 1.9%. Uneven stacks of 10 to 30 boxes fell in 10 of 72 tries and now in 3. The physics of a pyramid of 210 boxes takes up to a third longer, 0.04 ms.
- Things that start inside each other part at about half the speed.
- A fast kinematic body, such as a bat or a crusher, pushes what it meets in 2D and 3D, even when it moves further than its own thickness in one frame. It went through most things before.

## v0.0.283

- **Fixes v0.0.282.** Moving 3D things could stand still on the screen, or the game could end with an error, when things of different shapes moved at the same time. The game itself went on correctly behind the old picture. v0.0.281 and older don't have this.
- A new test draws 40 frames in a row, as a window does, and compares each with the same frame drawn alone. It does so in six scenes, where things move, come and go, are animated or cast shadows.

## v0.0.282

- 3D scenes with many still things stay fast when something is animated or has an `Lod`. Before, one animated model made the engine look at all of them again in every frame. With 100,000 cubes, that part of a frame takes 1.8 ms instead of 5.7, and 1.1 ms instead of 3.0 when nothing moves.

## v0.0.281

- Point and spot lights can cast shadows, with `Light shadows=true`. It is off without it, so games look as they did.

## v0.0.280

- A `Margin` beside an `Anchor` keeps a text or picture whole on the screen. A score in a corner no longer runs off the edge when it grows, on screens of any shape.

## v0.0.279

- A `Fade` beside `Levels` darkens the screen before the next level comes and brightens it after. The old level stands still meanwhile, so nothing happens to a player who can't see it.

## v0.0.278

- A recording written by hand can press a menu's button by its id, as in `click 5 play`, and wait until something is true, as in `wait count(all Enemy) == 0`. Frames after a `wait` count from that moment.
- Over the control channel and MCP, `press` takes the id of a `button`, too.
- When a scene gives a component a field that it doesn't have, the message lists the fields that it has.

## v0.0.277

- Buttons, sliders and lists can be turned off with `off=true` and hidden with `hidden=true`. Setting `focus` to true moves the focus to a widget, in the scene, from rules or from Rust.
- When the widget with the focus goes away, the next one gets the focus. It used to be the first one in the menu.
- A thing whose id is a word of the language, such as `continue`, gets a message that says so.

## v0.0.276

- Rules can ask whether two things touch: `touches(hero, coin)`. It works in 2D and 3D and needs a `Body` and a `Collider` on both.

## v0.0.275

- On Linux without `libxkbcommon-x11`, a game says in one line which package to install. It ended with a panic.
- The guide shows how to test saved progress in a recording, and `--saved` with `--replay` says so too.
- When the exam's export fails, it says why.

## v0.0.274

- Rules that change `Transform`, `Velocity3d` or `Angle` are about seven times as fast. For 10,000 things that move in each frame, they took 4 to 6 ms, and now it's 0.6 to 1 ms.

## v0.0.273

- glTF models that the camera can't see are left out, as the built-in shapes always were. Models with a skeleton are still always drawn.
- When a few of many meshes move, only those are worked out and sent to the graphics card again. With one of 100,160 cubes moving, a frame takes 2.4 ms less of the processor on a cloud computer.

## v0.0.272

- `bench/godot` plays 17 of Godot's own benchmarks in Godot and in NoirEngine, in turns, and says what isn't the same and which ones can't be compared.
- `NOIR_BENCH_SIZE=1920x1080` sets the size of the window for a benchmark, and its numbers have the mean too.

## v0.0.271

- Characters that ride against a wall stop there. The platform pressed them up to 1.3 pixels into each other and threw them back.
- The guide says that `vx` is the speed in the world while a hero is in the air, and how it keeps a platform's speed in a jump.

## v0.0.270

- Rules no longer use up their memory over time. A game that moved 10,000 things in 3D ended after 1,000 frames, and one with 10,000 things and `let rocks = all Rock` in `on tick` after a few minutes. What rules make in a frame is given back now.

## v0.0.269

- A run that stops on a mistake in the rules keeps what was saved before it.
- Copies of one game that save at the same moment no longer get in each other's way.
- On the web and Android, a game saves at once when the player leaves it. The last second could be lost.
- A damaged `main.rules` in an exported game is named. It could end the game without a word.

## v0.0.268

- The comparison with other engines says what wasn't fair. The sprites and the physics steps have no winner now, because NoirEngine was tuned with that sprite test and each engine's physics ran with other settings. Box2D 3.2, which is faster than our physics, is in it.
- Every old number says which version it's from, and the roadmap starts with games in Noira.

## v0.0.267

- GitHub builds the files of a release only when someone starts it by hand, and no longer after a push that changes how they are built. That build takes several minutes now.

## v0.0.266

- A character rides on a platform that moves sideways again, also with `friction=0`. That stopped in v0.0.258. It now goes exactly with the platform, in 2D and 3D, also when the rules set `vx` to 0 in each frame or a crate lies between the two. Before v0.0.258, such a hero slid back.
- `climb` has a new recording, because its hero no longer has to walk against the lift.
- While it stands there, `vx` is its speed on the platform. When it jumps or walks off, it takes the platform's speed along.
- A character is a dynamic `Body` with `fixed_rotation=true`. Everything else is carried by its friction as before, and a platform with `friction=0` is ice.

## v0.0.265

- An exported game only plays. It used to be the whole `noir` and also answered `exam`, `new`, `check` and `--control`.
- `noir` and every exported game are smaller: 23 MB instead of 31 on Linux, and 19 MB with the program from a release, which is built with more care now.
- `saved.txt` is on the disk before it takes the place of the old one, so a power cut can't damage it. The game writes it on the side and doesn't wait for a slow disk.
- The guide shows how to write a short break, such as a second between two points.

## v0.0.264

- Rules can make many more things. With an `Image`, a `Body` or most other parts of the engine, they ran out of memory at 167,000 things, and now it's more than a million. They have up to 1 GB instead of 256 MB, and each new thing takes less of it.
- When the memory does run out, the message says how much there was and how many things the game has.
- `noir run` prints its options only when the command itself was wrong, and not after a mistake in a game.

## v0.0.263

- The built-in letters have accents: all of Vietnamese ("TIẾNG VIỆT"), and what most European languages with Latin letters need. They stand above and below the line, so a text is as wide as before. New signs are `[ ] { } \ ~ | $ & @ ^`, curly quotes, dashes, `…`, `€ £ ¥ ₫`, `× ÷ °`, arrows and a heart. All of these were boxes.

## v0.0.262

- A `Counter` shows up to two digits after the dot, like `text(n)`. After adding 0.1 a few times it said 600.00055. The number itself stays as it was.
- The guide says how far a number counts, and that `coins:whole=0` and a `Counter` go further.

## v0.0.261

- A window with `--frames` or `--replay` ends when the rules stop with a mistake, with exit code 2. It used to stay open forever. Without them it still waits until you save a fix.

## v0.0.260

- `stop` stops everything in a scene without an `Again` too: timers, bodies and walkers stand still there for good, or until another level starts. Before, such a game went on spawning behind GAME OVER. A game that starts another round by itself needs an `Again` and `play_again()` for it.

## v0.0.259

- `noir check` names an `Again` that no key answers. A game could say PLAY AGAIN? without a way to do so, because the scene had no `bind` for it. `noir run` plays such a game and writes a `warning`.
- Clearer messages for mistakes that are easy to make: a word without quotes, as in `Body kind=fixed` under `spawn`, `player.x` in 3D, changing an item of a list, taking a letter out of a text, and `^`.

## v0.0.258

- Of two things that touch, the higher bounce and the lower friction count now, in 2D and 3D. Before, it was the average. A ball with `restitution=1` left a plain wall at half its speed, and a hero with `friction=0` hung in the air at a wall made of a box. Tilemaps already took the lower friction.
- **This changes existing games.** Things with different values bounce higher and slide further than before, and recordings of such games don't match anymore. To get the old bounce back, set `restitution` to half of what it was on the ball, if the wall has none.
- Pong and Breakout have new recordings for this, because their ball leaves the walls differently.
- A test of the memory counter failed in release builds, because the compiler left out what it tests. Games behave the same in both builds.

## v0.0.257

- 3D scenes with many meshes need much less work from the processor. With 100,160 cubes and a camera that stand still it's 0.5 ms a frame instead of 6, and 3 ms when something moves. Measured on one slow core in the cloud, without the graphics card's part.
- In Rust, `World::stamp::<T>()` tells whether any `T` may have changed since the last time.
- `Frame3d::instances` has two lists now: where each mesh is, and how it's drawn (`uses`).

## v0.0.256

- A game in a window doesn't stutter once a second anymore. The engine took a hash of everything in every 60th frame, also when nobody asked for it, and with 20,000 sprites that took about 50 ms. Now a window only does it with `--record`, `--replay`, `--control`, `--checkpoint-every` or a game for two. Exported games had the same stutter.
- The hash is the same as before and takes about 40% less time.
- A scene file with 100,000 things opens in under a second instead of ten.
- The numbers of `NOIR_BENCH_STATS` include the slowest frame, and the sprite test of the exam shows it. The test looks at the usual frame, so it never saw this stutter.

## v0.0.255

- After `stop`, each `Timer` waits for the next round, in 2D and 3D. A game that brings in enemies with a timer went on with it after GAME OVER, and the lives fell below 0. A timer whose thing has an `Always` goes on, such as one that leaves the end screen by itself. In a scene without an `Again`, timers go on as before.
- A 2D body stays where it is after `stop`, as in 3D. It kept falling behind GAME OVER, and a camera that follows it fell along.
- `Touches.thing` is empty while a game waits for the next round. In 3D, what touched the player at the end went on costing lives, because nothing moved apart anymore.
- A thing with an `Again` can also be the one that `stop` writes on. "GAME OVER" stays there until the text of the `Again` takes its place. Before, it was gone in the next frame.

## v0.0.254

- `over()` tells rules whether the game is over: from `stop` until `play_again()` is true. So `if over() and play_again()` is all a game needs, without a value of its own. In Rust it's `arcade::over(world)`.
- `stop` works in 3D. Bodies and a `Walker` stay where they are until the player asks for another round. Before, balls rolled on after the end and the player could walk off the floor.
- A level that starts a second time has its things in the order of the file again. The focus of a menu went to the last button after coming back to it, so Enter could press START OVER instead of PLAY. Recordings of games with levels don't match anymore after the first change of level, so make them again. They still reach their goals.

## v0.0.253

- Models that were made to do harm open or fail at once. One with 200,000 nodes inside each other hung the game, and a small `.glb` that names its data thousands of times filled the memory.
- A model can name a data file with a space, written `%20`, as the pictures could. Neither can lead out of the game's folder.

## v0.0.252

- A body that swings from one that stands still keeps its swing, in 2D and 3D. A pendulum still reaches its full height after a minute, where it was down to half before, and its beat is within 1% of the exact one.
- So recordings of games with such a joint don't match anymore, and need to be made again. All others stay the same.

## v0.0.251

- `noir check` lists every mistake in a scene and in its rules at once. Before, it stopped at the first one in the scene.
- It also names an action that no `bind` has and a sound that isn't there: ``there is no `bind jmp` in the scene. Did you mean `jump`?`` `noir run` still plays such a game, and writes a `warning` line for each.
- A component or field with a typo gets a "Did you mean".
- The shots in `examples/arena` make a sound. They asked for one that never existed.

## v0.0.250

- Rules in Noira can put numbers into texts: `show(ammo, f"{gun.shots} / {gun.most}")`. `text(n)` makes a text of a number, `text(n, 1)` says how many digits come after the dot, and `+` joins two texts. Before, only a `Counter` could show a number.
- `\"`, `\n`, `\t` and `\\` work in the texts of rules, as in a scene. A single `\` in a text is a mistake now, and the message says what to write.
- `held` and `pressed` can ask for an action whose name was put together, such as `held(f"p{n}_left")`.

## v0.0.249

- All 157 of Khronos' glTF sample models open. 16 of them didn't, because they asked for an extension that only refines a surface or had an animation of something other than a moving part.
- A model with moving parts but no skin plays its animations with a `Skeleton`, and a file can have several skins.
- Glass is see-through. Copies of a mesh (`EXT_mesh_gpu_instancing`), hidden nodes, triangle strips and fans, WebP images, a second way to lay out textures, and the starting shape of morph targets work.
- Models with many images load about twice as fast.
- [A new page](docs/gltf-models.md) lists what doesn't look right yet.

## v0.0.248

- F3 in a window opens a debug view: outlines of every collider in 2D and 3D, names, frames per second, and the systems that take the most time. `noir run --debug` starts with it.
- The same outlines and names go into screenshots with `--debug`, or with `"debug":true` over the control channel and MCP.

## v0.0.247

- Small games run 17% to 38% faster. A game that has no bodies, tweens, widgets and so on now skips those parts of the engine in every frame. Results stay the same.
- A game with rules in Noira starts a few milliseconds sooner, because Noira's compiler is checked once and not six times.
- In Rust, `Schedule::add_system_if` and `World::knows` do the same for a system of your own.

## v0.0.246

- A game whose `saved.txt` is damaged starts fresh and keeps the file as `saved.damaged.txt`. Before, an exported game closed again without a word. A file named with `--saved` still gives an error and stays as it is.
- A damaged number, such as `NaN`, is left out when a game reads its `saved.txt`.
- The guide lists `examples/shards` too.

## v0.0.245

- The comparison with other engines is up to date for NoirEngine. It now says that games can be written in Noira, and that web games don't have gamepads yet.

## v0.0.244

- Two web games on the same site don't share what they save any more when neither has a window title. The folder of the page tells them apart.

## v0.0.243

- `noir test` plays the recordings of a game and says which ones reach their goals. A goal is a line such as `goal plate.finished` or `goal score.Counter.value >= 5` in a replay.
- `noir run --goal` checks a goal at the end of a run, and `--record` keeps it.
- `examples/coins`, `examples/climb` and `examples/shards` come with a recording that plays them to the end.

## v0.0.242

- `examples/shards`, a small 3D game whose pickups are sensors with `Touches`. The docs show how to do this in 3D.
- When rules give a text where a color goes, the message says to leave out the quotes.

## v0.0.241

- When rules use something they destroyed, the message says what it was and where that happened: ``this `Shot` was destroyed in line 41``. It was "this thing was destroyed".
- When a component doesn't have a field and up to three others do, the message names those. For `Mesh scale=2` it says that `Transform` has one.
- The docs warn about a `Seek` that waits where the player starts.

## v0.0.240

- `OneWay` makes a platform, or a tilemap, that a hero can jump up through and stand on.
- `Group name=rock ignores="rock coin"` lets things pass through each other, in 2D and 3D. Rules can change it during play, for example so that a hero climbs down through a ledge.
- `examples/climb` has both.

## v0.0.239

- A sound can have a pitch. `play("hit", 0.4, random(0.9, 1.1))` makes each hit sound a bit different. In Rust it's `noir_core::audio::play_pitched`.

## v0.0.238

- Music goes on in silence while its `volume` is 0, as it does with `Volumes`. Before, the track started again from the beginning when the volume came back.

## v0.0.237

- A game can keep its best score and progress. A thing with `Saved` has its own components, the number of its `Counter` and its `Volumes` again in the next run. They're in `saved.txt` beside the scene, or in the browser's storage.
- `noir run --saved FILE` keeps them in another file, also headless. Without it, a headless run starts afresh and always gives the same results.
- Recordings have what was saved before they began, so they still play back exactly.
- `examples/climb` keeps the best score.

## v0.0.236

- A game can pause and play in slow motion. Give one thing a `Time`. `game.Time.speed = 0` stops everything that the engine moves, and 0.5 makes it half as fast. After a pause the game goes on exactly as if there had been none.
- `Always` keeps a thing going in a pause, such as a menu that slides in.
- `examples/climb` pauses with P.

## v0.0.235

- Things can move, turn, grow and fade by themselves. `Tween x=60 seconds=2 back=true repeat=true` on a platform makes a lift, and what stands on it rides along. `fade=0` lets a thing disappear, and `reverse=true` slides or fades it in. There are six ways to speed up and slow down.
- `Timer seconds=3 repeat=true` counts for a game, and `wave.Timer.done` is true once each time.
- A `Tween` that can't work, such as one on a body that falls, is a mistake with a clear message.
- The new example `examples/climb` has lifts, falling rocks and a title that fades out.

## v0.0.234

- Rules can play music. `Music sound=day` on a thing plays `sounds/day.ogg` over and over. Another `sound` fades over to that track, an empty one ends the music, and `fade` says how many seconds that takes. With `Keep` it goes on through a change of level, and it plays again after loading a saved game.
- `Volumes` sets how loud everything, the music and the sounds are, for a settings menu.
- `examples/coins` has music for each level, sounds, and M for silence.

## v0.0.233

- Rules can switch levels. Give one thing `Levels` and `Keep`, and set `game.Levels.next = "levels/two.scene"`. `now` is the level being played, so `next = now` starts it again, and `began` is true in its first frame.
- Rules and scenes can use things from a file. `Prefab file="slime.scene"` in a `spawn` or under an `[id]` brings everything the file describes.
- `noir check` reads each scene file that the rules name. A level that isn't there or has a mistake shows before anyone plays that far.
- After a change of level, a rule that uses a thing which isn't in the new level could name another thing in its message. Now it names every one that it could be.
- `examples/coins` has a second level.

## v0.0.232

- Rules can use the mouse and the sticks of a gamepad. `Pointer` on a thing says where the mouse is, and `over` whether it's on that thing's sprite. `Sticks` has both sticks. The new example `examples/aim` shows them.
- In a browser and on Android, a mouse that rests stays at its place on the screen when the camera moves, as on the desktop. Before, a game got the old place in the world until the mouse moved again.

## v0.0.231

- Rules can see what touches what. Add `Touches` to a thing with a `Body` and a `Collider`, and `coin.Touches.thing == hero` says who touches it. `below`, `above`, `left` and `right` say where something solid is, so a hero can jump only from the ground. It works in 2D and 3D, and with tilemaps.
- A `Touches` on a thing without a `Body` or `Collider` is a mistake with a clear message, both in a scene and in a `spawn`.
- The new example `examples/coins` is a small platformer in Noira: tiles to stand on, coins, and an enemy to jump on.

## v0.0.230

- Physics objects land on tilemaps. Give a `Tilemap` with `solid` characters a `Body kind=fixed`, and bodies stand on those tiles, roll over them and stop at them. Before, they fell through. Nothing catches on the edges between tiles. When a tile goes away during play, what stood on it falls.
- `noir check` says when a tilemap has a `Body` that can't work, because it would fall or because nothing in the map is solid.
- A tilemap without a `Body` plays as before.

## v0.0.229

- Games written in Noira run with Noira 0.2.22. In 0.0.228 none of them started, because the part of NoirEngine that reads their rules didn't build with that version.
- After `use hud`, `hud.show_place(1)` also works when `hud.na` is a file of your own. It means the same as `show_place(1)`. If the file has no such function, the message says so and suggests a similar name.

## v0.0.228

- Linux on Intel and AMD processors is supported again. Each release has a `noir-linux`, which needs glibc 2.35 or later. GitHub tests it without a window for pull requests, once a week and before a release. Pushes are still tested on Windows only, so they stay fast.
- Games use Noira 0.2.22, which has a file for Linux too.
- `noir exam` compares state hashes between Windows and Linux only, and has no item for Macs while they are paused.

## v0.0.227

- `noir fix` also converts libraries that only work in games, because they have a `component` or a function that doesn't say its types. Before, neither `noir fix` nor `noira fix` took them. Libraries that programs can use too are still for `noira fix`.

## v0.0.226

- The API guide for agents is shorter, so that it stays under 16 KB on Windows too, where each line end takes one more byte.

## v0.0.225

- A loop that counts what is near each thing could get some counts wrong, or stop the game with an error, when things had moved since a wider search in the same frame. It counts right now. Of 1,000 random games, this changed one.

## v0.0.224

- NoirEngine uses Noira 0.2.5. A game with a `noi.txt` has to name that version there.
- Games from before need a few changes, and `noir fix GAME` makes them. [The docs](docs/noira.md#games-from-before-00224) say what it does. Until then, `noir` names the file and says how to convert it.
- The first line `noira 1` or `noira 2` is gone. Games start right with the rules.
- `//` divides and rounds down, so `7 // 2` is 3. `/` always keeps the part after the dot, also between two `int`.
- `%` rounds down below zero, as in Python: `-7 % 3` is 2, and it was -1. That makes wrapping around the screen one line. In 1,000 random games, this was the only thing that changed how one plays.
- `expect`, `test` and `wait` can be names. When a game can't use a library because of a name in it, the message says which one.
- Rules are only read from `.na` files. `noir fix` renames `main.noi` and `main.noira`.
- The project manager is written in the new Noira, too.

## v0.0.223

- GitHub only runs the quick checks after a push: format, Clippy and the tests. The exam, the release build, the project manager in a window and the web test run every Monday and by hand. All but the web test also run for pull requests.
- A new push stops the tests of the one before.

## v0.0.222

- [Benchmarks](bench/languages/README.md) of one small game and four single rules in Noira and other languages. They come from Noira's repository. `python bench/languages/run.py` runs them.

## v0.0.221

- Two more tests for editing a game while it runs, which Noira had and NoirEngine didn't. One is for a search that has to notice what moves, the other for a component that the scene no longer has. Both already worked.

## v0.0.220

- The docs for games in Noira list the whole language and every function. Before, they sent you to Noira's README.
- Noira's tests for games are here now and run with NoirEngine's own. They also play 100 random games and check that each does the same as before, so a new Noira can't change how a game plays without anyone noticing.
- The entry for 0.0.219 said that libraries of games need `try` or `else`. They don't, and it's gone.

## v0.0.219

- NoirEngine uses Noira 0.1.76. A game with a `noi.txt` has to name that version there. The rules of games are written as before.
- `noir projects` says so when it can't save the list or the order of your games. Before, it closed.
- There is no Noira for Linux, Macs and ARM any more, so `noir` can't play games in Noira there unless `NOIRA_COMPILER` names one that you built.
- GitHub tests NoirEngine and makes its files on Windows only. The web test runs there too, and the Android test only starts by hand.

## v0.0.218

- The search of `noir projects` finds letters with other accents or none, so `duong` finds `Đường`. Names with accents are sorted with the others now, and no longer after z.
- Drawing the window of `noir projects` takes less work, most of all when the folders have long names.
- Only Windows on x64 is supported for now. Linux, Macs, ARM and Android are paused, and the README says so.
- GitHub works the project manager in a window on Windows with every change.
- `noir projects` can start on Linux and Macs too, but both are paused, so nobody tests it there. On Linux it needs SDL 3.4 or later from your system.

## v0.0.217

- Macs are paused for now. Releases have no files for them, and GitHub doesn't build or test there. The code for Macs with an Apple processor stays, so that they can come back.
- Macs with an Intel processor aren't supported any more. The last version for them is 0.0.212.

## v0.0.216

- A game can say `use noirengine`, which names the framework it is written with. It changes nothing yet, and games without it work as before.

## v0.0.215

- The README's quick start begins with the finished program to download and a game in Noira, which needs no Rust. Building from source comes after it.

## v0.0.214

- The part of Noira that is about games is now in NoirEngine, in `crates/noir_rules/rules`. It is called `noirengine`, in small letters: the framework that games are written with, while NoirEngine is the engine that runs them. So Noira can become a language for any program. Games play exactly as before. The first game you start takes about half a second longer, once.
- NoirEngine uses Noira 0.1.53. Functions in a game that say their types can use `int` now, whole numbers with 64 bits, as in a program.
- `noir check GAME` lists the mistakes in a game without playing it, and `--speed` says how each loop over things runs.

## v0.0.213

- `noir projects` can search your games by name or folder: just start typing. The line under the search sorts them by last change or by name, and it's remembered. Last change comes first now, and before that it was the order in which you added them.
- Its text boxes have a cursor that moves with the arrows, Home, End and the mouse, and Delete works.
- It gives memory back while it's open. In a test that drew it 200,000 times, it stayed at about 76 MB.
- It uses Noice 0.0.13 as a library, in `manager/libraries/noice`.

## v0.0.212

- NoirEngine moved to https://github.com/Noiraverse/NoirEngine, together with Noira, Noi and Noice. `noir` downloads Noira and the web player from there.
- NoirEngine uses Noira 0.1.36, so games can have several files and use libraries without setting `NOIRA_COMPILER`. docs/noira.md describes how.
- `noir new NAME --noira` begins the game with `noira 2`. For a game that is the same as `noira 1`.

## v0.0.211

- A game in Noira can have several files and use libraries, as Noira allows since 0.1.35. `use patrol` finds `patrol.na` in the same folder or in `libraries`. `noir run` reloads when any of them changes, also while one is missing or has a mistake, and a mistake names its own file. This needs a newer Noira than the 0.1.24 that NoirEngine downloads, so set `NOIRA_COMPILER` to one until NoirEngine moves to it.
- An export leaves out the folder `build`, where `noira run` keeps its files.
- Fixed the exam building web and desktop exports with Cargo when it could use the ready-made programs. `noir export` never had this problem.

## v0.0.210

- `noir export --web` needs no Rust either for games whose rules are all in Noira, when `noir` is from a release. The first time, it downloads the player for web pages, about 15 MB, from the same release and checks its SHA-256. After that an export takes about a second. All eleven sample games play in Chromium as on the desktop. A `noir` that you build yourself still builds the player with Cargo.
- The release workflow builds that player, tries a web export on each system, and now also takes Homebrew's Rust away on Macs.

## v0.0.209

- The release workflow also opens the project manager on Windows, on a machine without Rust and without NoirEngine's source.

## v0.0.208

- `noir projects` opens a window with your games, where you can make, import, run and remove them. NoirEngine still has no editor. The window is written in Noira with Noice, and only works on Windows with an x64 processor so far. The first time, it downloads SDL 3.4.22 from SDL's own release, checks its SHA-256, and keeps it for later.

## v0.0.207

- `noir export` needs no Rust and no NoirEngine source any more for desktop games whose rules are all in Noira. It takes less than a second, where it took minutes the first time. The game is a copy of `noir` with the finished rules in `main.rules` beside it, so keep the files together. All 555 test games that can be exported play as in `noir run`. Web, Android and games with Rust code are built as before.
- Exported games load their rules before the first frame. Since v0.0.196 that happened in the first frame, which took 11 to 16 ms on a fast Windows PC.
- [The benchmark](bench/noira/README.md) has new numbers for games built by Noira's own compiler. Exported games are slower than in v0.0.195, by about 0.01 to 0.04 ms a frame.
- The first lines of a new game in Noira name `noi run` too.
- The release workflow also exports a game without Rust, and writes `noirengine.txt` with the SHA-256 of each program, for Noi.

## v0.0.206

- The Web workflow on GitHub plays all eleven sample games in Noira in Chrome, where it played three. All of them end the same as on the desktop after 120 frames. It also runs when an example changes.

## v0.0.205

- All eleven sample games now have a version in Noira, in `examples/`. New are Pong, Breakout, Runner, Crossing, Climb, Block Hop, Loop and Ring. The Rust versions stay in `games/`.
- Each version was compared with the Rust one in at least 14 more games with random keys, with crashes and new rounds in them. Ten end the same, hash for hash. Ring has its own recording: `hypot` in Noira can differ from the engine's in the last digit, and its bots also remember where they stood a frame ago. With the same `hypot` in both, everything else in it is the same too.
- Fixed Swarm in Noira (`examples/swarm`), which ended a lost game a frame earlier than the Rust version.
- `noir exam --only scenes.noira` plays all eleven. It exports three of them, as before, because each export takes about half a minute.

## v0.0.204

- A `noi.txt` can have comments, empty lines and other lines above the one that names Noira, as Noi 0.0.10 allows.

## v0.0.203

- Games in Noira need nothing from Rust any more to be checked, run or reloaded. The `noira` crate is gone from NoirEngine, and with it `NOIRA_COMPILER=crate`. All 1,123 test games play the same without it. `noir export` still needs Rust, because it builds the engine into the game.
- `NOIRA_COMPILER` has to be Noira 0.1.20 or later.
- If you change the `gravity` line of a scene while a game in Noira runs, it works at once.

## v0.0.202

- A scene can set the gravity of its 2D bodies with a line such as `gravity 0 0`, next to `view` and `clear`. Before, only Rust code could do that. A saved game and a new level keep their own, and a `Gravity` resource in Rust code still wins. If you change the line while a game in Noira runs, start the game again to see it.

## v0.0.201

- A workflow on GitHub builds ready-made `noir` programs for Windows, Linux and macOS. It tries each one on a machine without Rust and without NoirEngine's source: `noir new demo --noira`, then `noir run`. It publishes nothing.

## v0.0.200

- `noir` keeps Noira's compiler in the folder of [Noi](https://github.com/Noiraverse/Noi), Noira's package manager, and uses the one that Noi downloaded if it is there. The SHA-256 is still checked each time. The old copy in `NoirEngine` in your cache folder isn't used any more, so you can delete it.
- If a game's folder has a `noi.txt` that names another Noira than the one NoirEngine uses, `noir` stops and shows both versions.
- A `noir` without its source says how to get it when a command needs it.

## v0.0.199

- NoirEngine uses Noira 0.1.24, where it used 0.1.0. Games can use everything that came since, such as `touching`, and `whole` fields count exactly and can go below 0. `noir` downloads the new compiler, about 1.6 MB, the next time you run a game in Noira.
- Noira's own compiler now also builds the rules of games for the web and Android. `NOIRA_COMPILER=crate` still exports them through Rust.
- 1,117 of 1,123 test games end the same as in Rust, or stop with the same mistakes. Five differ because `whole` fields can now go below 0, and one makes twice as many shots every frame until its memory is full. The 647 that can be exported for the web play there as on the desktop.

## v0.0.198

- The [roadmap](docs/roadmap.md) says that Noice, Noira's own graphics library, will later draw NoirEngine's games in 2D and 3D, and what has to hold before it replaces the Rust version.

## v0.0.197

- `noir new NAME --noira` makes a game with its rules in Noira: a `main.scene` and a `main.na`. `noir run --scene NAME` plays it straight away, without a Rust build. Without `--noira`, `noir new` still makes a game in Rust.

## v0.0.196

- Games in Noira are now built by Noira's own compiler, in `noir run` and in exports for Windows, Linux and macOS. In `noir run`, 200 frames of the largest test game take 0.26 s where they took 2.9, and a small game starts about 45 ms later. 1,122 of 1,123 test games end the same as before. The other makes twice as many shots every frame, and now stops with a message.
- The first time you run a game in Noira, `noir` downloads the compiler (Noira 0.1.0, about 1.3 MB) and checks that it is the right file. It works without internet after that.
- `NOIRA_COMPILER=crate` brings back the old way for comparing. Games for Android and the web still go through Rust, until NoirEngine moves to a newer Noira.
- Fixed games in Noira with a `whole` field that crashed at the start when exported with v0.0.194 or v0.0.195. Only exports through Rust had this, which were the ones without `NOIRA_COMPILER`.

## v0.0.195

- `noir export --web` with `NOIRA_COMPILER` set to a Noira from before 0.1.20 exports the rules through Rust again, because rules from those versions could skip things in the page. The web test on GitHub builds Noira 0.1.21 for itself.
- Fixed a test that failed in v0.0.194: it expected the new `int` columns to be refused.

## v0.0.194

- With `NOIRA_COMPILER` set to Noira 0.1.19 or later, a game's `whole` fields count exactly from -2,147,483,648 to 2,147,483,647, also in the scene file. The engine's own whole fields, such as `wait` of `Again`, still can't go below 0. Recordings made before still play.
- Don't export games for the web with a Noira from before 0.1.20. Their rules could skip things in the page, depending on what else was in its memory.

## v0.0.193

- The [roadmap](docs/roadmap.md) says that the engine will move from Rust to Noira, one part at a time, where it said Rattle before. Rust stays until Noira can open windows and draw. The experiments in `rattle/` stay as they are.

## v0.0.192

- Games exported for Android with `NOIRA_COMPILER` set have their rules in the APK as `libnoir_rules.so`, and Android installs that with the game. Before, each start of the game wrote the rules to its own folder and loaded them from there. Android 17 is stricter about loading code that way.
- The web test on GitHub runs in Chrome. Its first run started Chromium, which showed nothing. When a page says nothing at all, the test now shows what the browser said last.

## v0.0.191

- With `NOIRA_COMPILER` set, `noir export --web` puts rules built by Noira's own compiler into the page. So games for the web can use `touching` too, with Noira 0.1.11 or later. 648 test games play the same as on the desktop, or stop with the same mistake. The largest of them takes about 1.4 ms a frame instead of 2.2, and three smaller ones take about as long as before. Without `NOIRA_COMPILER`, nothing changes.
- GitHub plays three games in Chrome after each change to this part.

## v0.0.190

- With `NOIRA_COMPILER` set to Noira 0.1.11 or later, games can use everything that is new in Noira, such as `touching`. Noira's own compiler now checks the rules by itself, where the `noira` crate used to refuse what it doesn't know. It also lists every mistake at once in more cases. Games for the web can't use the new parts yet, and `noir export --web` says so.
- NoirEngine refuses rules from a Noira that is too new for it, and names what it doesn't know, where it would have misread them or crashed.

## v0.0.189

- Spheres less than about 3 pixels wide on screen are drawn with fewer triangles. A far view of 100,000 mixed shapes takes 9.3 ms a frame on a Radeon Pro WX 2100, where it took 12.3, and 9.9 on an Intel UHD 770, where it took 14.8. In that view, about 1 pixel in 400 changes noticeably, all on the edges of tiny spheres. Nothing flickers or jumps as the camera moves.

## v0.0.188

- The Android tests on GitHub start their emulator themselves, because the first version of them could not find it.

## v0.0.187

- The renderer uses glam 0.34. Recorded games play out as before, and pictures of 3D scenes look the same.

## v0.0.186

- `noir export --android` can put rules built by Noira's own compiler into the game, one library for phones and one for the emulator. That needs `NOIRA_COMPILER` set to Noira 0.1.7 or later. With an older one or none, nothing changes. GitHub plays three games in an emulator after each change to this part.
- An exported game on Linux or macOS leaves no unpacked rules behind when it is killed.

## v0.0.185

- The renderer uses version 0.33 of glam, its math crate. Every recorded game plays out as before. In a few 3D scenes, up to 12 of a picture's 230,400 pixels change, too little to notice.

## v0.0.184

- `NOIRA_COMPILER=download` no longer fails when several parts of one `noir` need Noira's compiler for the first time at the same moment.

## v0.0.183

- The tests on GitHub use the current versions of the actions that save and load results.

## v0.0.182

- GitHub now tests `noir run` and exported games with Noira's own compiler too, on Linux, Windows and macOS.

## v0.0.181

- With `NOIRA_COMPILER=download`, NoirEngine gets Noira's own compiler by itself. It downloads Noira 0.1.0 once, checks the file's SHA-256 each time, and works without internet after that. If the download fails, the message says why and how to do it by hand.

## v0.0.180

- `NOIRA_COMPILER` now needs Noira 0.1.0 or later, the first one that is written only in Noira. NoirEngine refuses rules built by an older one and says why. With NoirEngine 0.0.179, that new compiler makes `noir` crash.

## v0.0.179

- With `NOIRA_COMPILER` set, `noir export` also puts rules built by Noira's own compiler into games for Windows, Linux and macOS. The game is still one file. It's switched off for now, like the same step for `noir run`. Seven exported games end the same as before on Linux, and so do 1,122 of 1,123 test games played the way an export plays them. The largest game is about as fast as before.
- `NOIRA_COMPILER` now needs Noira 0.0.106 or later. With an older one, a `near` loop could miss something that moved during the loop.

## v0.0.178

- The first step towards Noira's own compiler, switched off for now. With `NOIRA_COMPILER` set to that compiler (0.0.105 or later), `noir run` has it turn a game's rules into machine code and runs that, also after each save. In 1,122 of 1,123 test games, the result is the same as before. The other makes twice as many shots every frame, and now stops with a message instead of getting slower and slower.

## v0.0.177

- Scenes with many 3D objects draw faster on the Radeon Pro WX 2100, where v0.0.175 had slowed the drawing down. With 100,000 mixed shapes, a frame takes 12.5 ms where it took 14.1. The card reads small packed numbers slowly for every vertex, so the shader now unpacks them.

## v0.0.176

- Spheres that cover few pixels of a shadow map are drawn into it with fewer triangles. A sphere 1 m wide takes a quarter of them in the farthest and largest of the three. In 8 test pictures with 625 spheres each, about 1 pixel in 40,000 changes by more than 16 of 255, all on the edges of shadows.

## v0.0.175

- Each 3D object takes 48 bytes on its way to the graphics card, where it took 68. Handing over 100,000 mixed shapes takes about half as much processor time on a cloud machine. In 37 test pictures, 347 of 13 million pixels changed, each by 1 of 255.

## v0.0.174

- Rules that look for nearby things are about 200 times faster in `noir run`, with Noira 0.0.37. In a test with 10,000 enemies and 2,500 shots, they went from 2,276 to 11 ms a frame on a cloud machine, and the game ends in the same state. Exported games are about as fast as before.
- `noir run` and `noir export` say so when a Noira file is a program with `fn main()` and not a game, and name the command that builds it.

## v0.0.173

- Objects are drawn into the sun's shadow maps only where their shadows can land. Before, everything on screen was drawn into all three. On a PC with a Radeon Pro WX 2100, those three passes took 11.5 of the 28.7 ms of a frame with 100,000 shapes, none of which cast a visible shadow. Pictures stay the same.

## v0.0.172

- Sprites go to the graphics card the way they did before v0.0.171. The reused upload memory saved nothing on a Radeon Pro WX 2100 or an Intel UHD 770, so it's gone again.

## v0.0.171

- On the desktop, sprites go to the graphics card through memory that is used again every frame. Handing over 10,000 of them takes about 0.022 ms of processor time where it took 0.036, measured on a cloud machine without a graphics card. The web version hands them over as before.

## v0.0.170

- Dependabot leaves bincode alone. It is no longer maintained, and moving to version 2 needs code changes in how saved games are written.

## v0.0.169

- Games in Noira count exactly past 16,777,216 too, live and exported, with `add` and `set` on a `Counter`. Reading `score.value` in the rules still gives the nearest number that a plain 32-bit one can hold.
- Noira is now 0.0.24, whose compiled rules find nearby things faster.
- A mistake that shows while an exported game runs names the rules' real file, such as `main.na`, as `noir run` does.
- The warning about two rules files says which one the game plays by first.

## v0.0.168

- Dependabot no longer suggests bincode 3.0.0, which is only a notice that bincode is no longer maintained and does not build.

## v0.0.167

- Dependabot now also keeps the GitHub Actions up to date, and looks once a month instead of every week. It leaves Noira and libm alone, because recorded games depend on their exact versions.

## v0.0.166

- The GitHub page has a Sponsor button, and the README links to it, for anyone who wants to support NoirEngine.

## v0.0.165

- Small spheres are drawn with fewer triangles: 960 when their radius on screen is under 12 pixels, and 224 under 3 pixels, where it was always about 4,000. Larger ones look exactly as before. The pixels that change are on the edges of small spheres: about 1 in 2,000 in one test scene, and 3 in 1,000 in another with 100,000 tiny cubes, spheres and planes. Nothing jumps as a sphere comes closer.

## v0.0.164

- A `Counter` keeps whole numbers exactly past 16,777,216 when Rust code counts with `count` and `set_count`, which now also take an `f64` or a `u32`. Rules in Noira still round past that. Below it, every counter shows, saves and hashes as before.
- For Rust code that reads a `Counter`: `value` and `end_at` are now an `Amount`. Compare it with an `f32` as before, or turn it into a number with `f32::from(counter.value)`.
- Noira is now 0.0.21, which makes compiled rules that search for things nearby faster.

## v0.0.163

- The benchmark of Noira against Rust now has better Rust versions, and its results are corrected. On a Windows PC with 10,000 enemies, Noira's rules are about 7 times faster than ordinary Rust in one game and 1.6 times faster in the other. Rust tuned by hand is the fastest in both. The page said before that Noira was 5 to 20 times faster than ordinary Rust and level with tuned Rust.

## v0.0.162

- A game's Noira rules can be called `main.na`, `main.noi` or `main.noira`. `main.na` is now the usual name, and the examples use it. If a folder has more than one, the game plays by the first of them in that order, and `noir` warns about the one it ignores. Games with a `main.noira` work as before.
- Mistakes in the rules start with the file's real name, such as `main.noi:3:10`.

## v0.0.161

- Preparing plain sprites takes far less time: about 0.02 to 0.03 ms for 10,000 of them where it took about 0.1, measured on a cloud machine.
- Sprites outside the camera's view aren't sent to the graphics card. In a world of 100,000 sprites with a few thousand in view, preparing a frame takes about a quarter of the time, and there is far less to draw. Their images still load at the start, so nothing waits when one scrolls into view.
- For Rust code that reads a `Frame`: `frame.quads` holds only the sprites that can be seen.
- New in `View`: `rows` reads a component's values straight from the storage, and `entity` gives the entity in a slot.

## v0.0.160

- Scenes with many separate 3D meshes take less time to prepare. For 100,000 cubes, listing them takes about 4 ms where it took 15, and handing them to the graphics card about 7 where it took 11, measured on a cloud machine without a graphics card. The gain depends on the processor. The picture is the same as before.
- The renderer's own drawing tests run one at a time, because one of them crashed once on Windows.

## v0.0.159

- A benchmark of Noira against Rust in the engine, in `bench/noira`: two games with 10,000 enemies, each written in Noira, in ordinary Rust and in tuned Rust. All three end in the same state. (The first results were too kind to Noira. v0.0.163 corrects them.) `python tools/bench_noira.py` runs it.

## v0.0.158

- `noir export mygame` works on Linux and macOS when the folder is given as a relative path. It stopped with "cannot start the exported game".
- Drawing sprites that show different images or different cells of a sheet takes about half the time to prepare.
- `noir --version` prints the version and the commit it was built from.
- The install line for Linux includes a C compiler, which a new system doesn't have.

## v0.0.157

- `noir export` works for games written in Noira, on desktop and the web. The rules are compiled, so 10,000 enemies chasing the player take 0.014 ms a frame, where `noir run` takes about 11. Flappy, Swarm and Asteroids play the same as in `noir run` on every frame of their recordings.
- The exam has a new check for this, `scenes.noira`.
- Noira is now 0.0.18.

## v0.0.156

- NoirEngine builds on Linux without the sound and gamepad packages: add `--no-default-features` to `cargo install`. The window then runs without sound and gamepads and says so when it starts. Everything else works, and games made with `noir new` build without the packages too.
- When a game's build stops because those packages are missing, `noir exam` and `noir export` name the line that installs them.

## v0.0.155

- A scene's sprites go to the graphics card straight from the engine's storage, at 28 bytes each where they took 56. With 15,000 sprites, preparing a frame takes about 0.3 ms instead of 0.5, and 1.3 instead of 1.8 when they have a `Layer`. Every pixel is the same as before.
- For Rust code that builds or reads a `Frame`: the scene's sprites are now in `frame.quads`. Tiles, text, particles, buttons and anchored things are still in `frame.sprites`.

## v0.0.154

- Moving things by their velocity is about 10 times faster, and more in a game that also has physics bodies.
- A 2D physics step with 5,000 bodies takes about 15% less time. The physics itself is unchanged, and so are state hashes and replays.
- Noira is now 0.0.14.

## v0.0.153

Groundwork for exporting games whose rules are written in Noira. State hashes and replays don't change.

- A game can have its rules compiled in, and plays by them on the desktop and the web without its `main.noira`. The part of Noira that compiles them for the engine isn't ready, so `noir export` still can't export such a game. It now says so instead of leaving the rules out.

## v0.0.152

- Sprites with images are quicker to draw. Listing 10,000 of them that share 8 image files takes about a fifth of the time it did.
- Games exported to the web or Android no longer stutter once a second when they have many things in play. The player worked out the state hash every 60 frames, only to log it. It now does so once, at frame 120.

## v0.0.151

The engine stores components in a new way, so games with many things run faster. State hashes, replays and scene files don't change.

- Looking up an entity's component takes less than half the time, and listing 10,000 sprites to draw about a fifth, measured on one computer against v0.0.150.
- `join` and `join_mut` now go in the same order as everything else, lowest entity number first.
- `world.view::<T>()` looks up one component of many entities faster.
- A small component that few of many entities have can use more memory than before: up to 64 bytes for each entity. Larger ones only use what they need.
- Code that calls `World::slots`, or the row methods of `Declared`, needs a small change: `slots` returns the generations as a new list, and declared values are read through `World`.
- Noira is now 0.0.11.

## v0.0.150

Games can have their rules in [Noira](https://github.com/Noiraverse/Noira) instead of Rust ([docs](docs/noira.md)). State hashes and replays don't change.

- `noir run` plays by the `main.noira` next to a game's scene. The rules can use every engine component, and drawing, sound, physics, input and replays work as in a Rust game.
- An edit to the rules or the scene reaches the running game as you save it, and the game goes on from where it was. Games without a `main.noira` still start over when their scene changes.
- A mistake is reported with its line and column. One that only shows during play stops the game with the message on screen until it's fixed.
- `examples/flappy`, `examples/swarm` and `examples/asteroids` are Noira versions of three Rust games, and they match those games' recordings at every checkpoint.
- Noira games can't be exported yet, and their rules run slower than Rust.

## v0.0.149

Groundwork for games whose rules are written in [Noira](https://github.com/Noiraverse/Noira). You can't run one yet. State hashes and replays don't change.

- A game file can describe its own components, with no Rust type behind them. They load from scenes, go into saves and count in state hashes like any other. Each field's values sit together in one array.
- Code can read and change any component's fields by name while a game runs, and gets a message when a value isn't allowed.
- A save of a `Tilemap` that sets `cols` or `rows` without an `image` keeps them.

## v0.0.148

Two computers can play one game over a network. State hashes and replays don't change.

- `noir run --host PORT` waits for another player and `noir run --join ADDRESS` joins them. Any game whose actions start with `p1_` and `p2_` works, with no other change ([docs](docs/api-input.md#two-players-on-one-computer-or-two)).
- Only the players' actions cross the network. The two games compare state hashes once a second and stop if they no longer match.
- The game says when it's waiting for the other player, and when they have left.
- `examples/volley` is a small game for two, on one keyboard or two computers.

## v0.0.147

3D bodies can be joined, and characters can walk. That completes the 3D physics row of the [feature table](docs/feature-comparison.md). State hashes and replays don't change.

- `Joint3d` ties two 3D bodies together with a hinge, a ball joint, a slider or a weld, with limits on hinges and sliders ([docs](docs/api-3d.md#joints)).
- `Walker` moves a 3D character by the keys or the left stick. It walks away from the camera, climbs steps and slopes, slides along walls, jumps, rides moving platforms and shoves loose bodies ([docs](docs/api-3d.md#a-walking-character)).
- `Collider3d` has a `capsule` shape.
- `examples/character` shows them together.
- Android exports were checked in the emulator: images, fonts, models and touch controls work. Nobody has heard their sound yet.

## v0.0.146

Fixes for the new level, pathfinding and touch code. State hashes and replays don't change.

- A `Seek` whose target was very far away froze the game, because `nav::clear` checked every step of the way there. It now checks only the part of the line that crosses a tilemap.
- `nav::path` to a point far off the map could overflow, which stops a debug build. It now says there is no way.
- A save made after `change_scene` remembers which level is being played. `CurrentScene` was missing after loading one.
- If the system never reports that a finger lifted, the next touch lets go of the left mouse button. It used to stay down.
- A new fuzz target, `levels`, switches levels and spawns prefabs from damaged files in a running game. It has found no bugs so far, and joins the weekly run ([docs](docs/testing.md#fuzzing)).

## v0.0.145

Web and Android exports carry the whole game. State hashes and replays don't change.

- Exports now include a game's images, fonts, glTF models and sounds. Before, only scenes and tilemaps went in, so sprites drew as white boxes and games were silent.
- Games on the web and Android play sound. Browsers allow it only after a key press, click or tap, so music waits for the first one, and effects before it are skipped.
- `noir export` builds the players in `target/player-build`. It shared `target` with the workspace's own web build, and running both could stop the next export with "multiple different versions of crate `noir_core`". The first export after this update takes longer.
- `noir new` and `noir export` find the engine again when its folder has moved, as long as `noir` is inside it or run from it. If they can't, they say what to do (TEST-17).

## v0.0.144

Security and exam fixes:

- `noir mcp` keeps the files `noir_launch` reads and writes (`scene`, `replay`, `record` and `result`) inside the folder it runs in. An agent misled by text in a scene or on a web page could otherwise read or overwrite any file on the machine (SEC-3). This changes behavior: an agent can no longer launch a game in another folder by its full path. Start `noir mcp` in the game's folder, or a folder above it.
- The exam's score line says how many items passed only on their second run, and the result file has `passed_on_second_run` (JUDGE-8). A timed item that failed without measuring anything isn't run again, its time no longer includes the two-second wait, and the comment now says which run's numbers come first (CODE-18).
- The memory count leaves out allocations that failed (CODE-20).
- `tools/build-web.sh` finds the wasm file when `CARGO_TARGET_DIR` is set (JUDGE-6).
- The game size item says what it counts: non-blank lines (JUDGE-11).

Rechecked on v0.0.142 with each finding's own repro: these already hold. A scene's asset paths can't leave the game's folder (SEC-1), so errors no longer confirm files outside it (SEC-6). Screenshots over the control channel stay in their folder (SEC-2). A connection that starts like an HTTP request is closed, and a line over 1 MB closes the connection (CODE-6, SEC-4). 3D save games keep body velocity (TEST-1). Off-grid checkpoints are refused (TEST-8). Huge emitter rates and bursts are refused (TEST-12).

## v0.0.143

Most of the gaps in the [feature tables](docs/feature-comparison.md) are filled. State hashes and replays don't change.

- `change_scene` switches levels while a game runs, and `spawn_prefab` adds what a scene file describes. `Keep` carries an entity, such as the player, from one level to the next. One replay covers the whole game (docs).
- `Parent` fixes an entity to another one, in 2D and 3D ([docs](docs/api-2d.md#attaching-entities)).
- Touch controls on the web, on Android and on Windows touch screens. They are made from the game's `bind` lines, or placed with `TouchPad` and `TouchButton` ([docs](docs/api-input.md#touch)). Not tried on a real phone yet.
- `Seek` walks an entity around walls to a target, and `nav::path` finds the way for your own code ([docs](docs/api-2d.md#finding-a-way)).
- Tilemaps draw pictures from a sheet with `image=`.
- 3D physics: `Velocity3d`, `push`, `raycast`, `ballcast`, sensors and contact events ([docs](docs/api-3d.md#physics)).
- glTF models use their normal, metallic-roughness, occlusion and emissive textures, and unlit models are no longer lit.
- `noir run --profile` and the control channel's `profile` say how long each system takes.
- The new example `examples/chase` shows most of this in one scene.

## v0.0.142

Input and live-reload fixes:

- A key already held when the window gains focus no longer acts, so Escape held while switching to the game doesn't quit it. Only its release counts (PLAYBACK-1).
- Unplugging a gamepad lets go of its buttons and centres its sticks. Before, they stayed held (PLAYBACK-2).
- `pointer` follows the camera. When the camera moves under a still mouse, the world position under it is sent again (PLAYBACK-3).
- Escape at a press-a-key prompt cancels the prompt. It used to close the game (PLAYBACK-4).
- Rebinding a game action to a menu key leaves the menu that key, and never takes an action's last key away. A rebind could leave menus with no keys for good, since it's saved in `bindings.txt` (PLAYBACK-6).
- The web and Android players take the mouse (buttons and `pointer`) and stop when game code inserts `Quit` (PLAYBACK-10).
- Sounds added to `sounds/` while the game runs load. The check now compares each file's name, time and size, and a `sounds/` folder made after the start counts (PLAYBACK-11).
- A key's release ends what its press started, even when the key was rebound in between (PLAYBACK-18, PLAY-4).
- Every scene gets the menu keys, so a menu that game code adds works. Before, only a scene file with a widget got them (PLAYBACK-19). So keys bound to the menu actions now also send them in every scene: Space is `ui_ok` as well as what the scene binds, and the arrow keys are `ui_up` and so on. They do nothing without a menu.
- A reload no longer drops the new scene's first sounds (PLAYBACK-21), and sounds made while paused play then, not all at once on resume (PLAYBACK-22).
- After a reload broke on a missing or bad include, fixing that file reloads the scene. The watch list used to miss it (CORE-6).
- A key held through a reload keeps acting in the new scene (CORE-10).
- A headless game run with `--control` refuses `resume`, since it has no clock and moves only with `step`. It used to accept it and then refuse `step` (PLAY-21).

Exam and export changes:

- The soak's frame-time rule changed after its last run failed on a busy PC. Each minute it now logs the median and p99 frame time and the CPU other processes used, to `target/exam-soak-minutes.txt`. It compares the quietest late minute with the quietest early minute, on both the median and the p99, with the same tolerance as before (25% plus 0.5 ms). The quietest minute is the one where other processes used the least CPU. It also prints the p99 over each whole window. Load from other programs comes and goes, while an engine that slows down is slower every minute, so this separates the two while still catching hitches that grow.
- A kept soak or Android result names the commit noir was built from, recorded at build time. The soak can then run on a PC that has only noir.exe, with no git or Rust.
- Game code can read the game's own files with `noir_cli::read_file("levels/two.scene")`, on the desktop and in web and Android exports. Exports build in every `.scene` and `.txt` file in the game's folder, subfolders included, whether or not main.scene names them.

## v0.0.141

- A kept soak or Android result now names the commit the check started from. It used to name the commit checked out when the check ended, an hour later for the soak, which could claim a test of code that never ran.
- Two timed exam items failed on a PC that was in use, so the exam score is 94 / 97 until they are measured again on a quiet machine. A clean release build took 148 s against a 120 s bar (114 to 116 s before), and the one-hour soak failed. Memory stayed flat (4.82 MB at minute 5 and at the end, +0.02%), but the p99 frame time rose from 2.01 ms early to 6.14 ms in the last 10 minutes. The cause isn't known yet: that run kept no per-minute numbers, and other work was running on the PC during the hour. Both will be measured again.

## v0.0.140

The fuzzers run on GitHub every Monday, for 15 minutes on each kind of file. No engine code changes. The versions between v0.0.132 and this one were set aside for work that was already under way, so they may land after it.

- `.github/workflows/fuzz.yml` is separate from CI, so a find never blocks a commit. It keeps the file that broke something for download, and starts each week from the files that reached new code before.

## v0.0.139

- Install size is measured exactly, so NoirEngine and Bevy no longer tie at 1.8 GB. All three Rust engines share the same Rust toolchain (1,404 MB without extra targets). What differs is the crate sources each test project's Cargo.lock pulls in: NoirEngine 550 MB (338 crates), Fyrox 740 MB (592) and Bevy 874 MB (573). The totals are NoirEngine 1.95 GB, Fyrox 2.14 GB and Bevy 2.28 GB. Godot is still the smallest at 1.5 GB. docs/engine-comparison.md explains how it was measured.

## v0.0.138

- Charts and tables say plainly which way wins, and the best result stands out. Each chart's badge reads ↑ Higher is better on muted sand or ↓ Lower is better on muted slate, and the winning row has a gold band and outline with its value in gold. The tones are soft so they're easy on the eyes on light and dark pages. The comparison tables in the README and docs/engine-comparison.md have a **Better** column instead of a small arrow after each name.

## v0.0.137

- Ring (games/arena) plays the built-in `hit` sound when an enemy bites the player. It asked for `hurt`, which isn't a sound, so the bite was silent.

## v0.0.136

Fixes for the Android player, found on a real phone:

- Android could start the game again in the same process, after Back or a settings change, and the player crashed. winit allows one event loop per process. The player now ends its process when the game ends, and if Android starts it in an old process anyway it exits cleanly instead of panicking. The activity also handles every settings change itself (dark mode, font size, language, a keyboard plugged in and others), so those no longer restart it.
- Letter and digit keys work. The phone's keyboard app takes their press and passes on only the release, so a release with no press before it now counts as a tap: the press on that step, the release on the next.
- Back leaves the game. winit marked it handled, so it did nothing.
- The game runs full screen, so the status bar no longer covers the HUD.
- The screen stays on while a game plays.

## v0.0.135

- Web and Android exports load included scenes and tilemap files. `noir export --web` and `--android` build every `.scene` and `.txt` file beside `main.scene` into the player, which had no game folder to read them from. A scene that used `include` used to show a black page while the export reported success. A file the scene names that isn't there is now an error naming it (TEST-4). Sounds, images, fonts and models are still missing from those exports.

## v0.0.134

- The exam's kept results expire. The one-hour soak and the Android run save their result with the commit they ran on. Other exam runs count that result only while it's at most 50 commits old, and fail with "run it again" after that. A result with no commit, from before this change, fails too. Before, a pass from long ago counted forever (JUDGE-3).

## v0.0.133

- A recording made while the scene reloads now plays back. A reload starts a new world at frame 0, so the recording starts over with it: it holds the run since the last reload, against the scene as it was saved. Before, inputs and checkpoints from the old world stayed in the file, and playback diverged (TEST-7).

## v0.0.132

Fuzzers now throw damaged files at every loader. These are their first finds, all fixed. State hashes and replays don't change.

- `tools/fuzz.sh` runs fuzz targets for scenes and saves, replays, models, images and sounds. [docs/testing.md](docs/testing.md) says how to use it.
- A save keeps the particles that are in the air. They were lost before, so the loaded game had a different state hash until they would have died.
- A damaged glTF or GLB model gives an error. Wrong data types, missing accessors, empty accessors, overlapping values, offsets past 4 GB and a wrong file length could each end the game.
- A model whose animation moves something the engine doesn't know, such as a material color, plays the rest of the animation. It used to end the game.
- A skinned model that names bones it doesn't have is refused in every case. A skin without bones, or a damaged weight, used to slip through.
- JPEG textures over 4096 pixels on a side are refused from their header, like PNGs, before they use any memory.
- A damaged Ogg file can't make the decoder ask for gigabytes of memory.
- Kani proves three rules of the random number generator for every possible state, and Miri finds no misuse of memory in the engine's allocator. New tests save and load every text of up to 3 awkward characters, and check that no checkpoint a replay may name is ever skipped.

## v0.0.131

Every game now has a picture in the README. No code changes.

- The Games section has three groups: the 11 sample games, 12 games that AI agents built from this repo, and the sample games on an Android phone.
- The new pictures are in `docs/images/agents/` and `docs/images/phone/`.

## v0.0.130

Twelve agents each built a game from the docs at v0.0.120. All 12 games worked, and the agents reported where the docs led them wrong. This release fixes those places, and a new exam item keeps the docs honest.

- The example scene in `docs/api.md` loads. Its comments were at the ends of lines, which scene files don't allow, and the docs now say so (TEST-5).
- A new page, api-world.md, lists the `World` calls with their signatures: spawning, components, queries, deferred changes and resources. It also covers `world.rng`, `FIXED_DT`, the cross-platform `math` functions, and loading and saving scenes from Rust. `docs/api.md` is shorter and links to it. Its "Not yet" list is gone, because Ogg sounds and rotated sprites both work.
- The control channel's `query` reads any component a scene can use, built-in or the game's own. The reply gives each entity's scene `id` and its fields as a scene file names them (CRITIC-10). `press` in the guide lists the real key names, not only the sample's.
- `noir run --scene` on a game crate says that it plays the scene without the game's Rust code. If the scene uses the game's own components, the error names `cargo run --release -- run` (NEW-7). `noir new` and the README now show that command for playing a new game.
- `noir export` leaves development files behind: `tests/`, `scripts/` and `tools/` at the top, and replays, exam goals, `.rs`, `.md` and script files anywhere. The docs list what an export holds.
- The README puts the Linux packages in the first line of the install commands. On Linux, `noir new` prints the `apt` line when they're missing.
- `prod.agent_docs` replaces `prod.docs_site` in the exam. It passes when every scene and replay example in `docs/` loads, every Rust example compiles against the engine, every scene component, control command and prelude item is named, and `docs/README.md` links every page. It failed on the docs before these fixes. The exam is at 96 of 97.
- Known issues: the lines for the api.md example and for `Angle` (fixed in v0.0.127) are gone. New lines say that game code can't push a 3D body yet, and that `watch` returns only position and velocity.
- `docs/godot-comparison.md`, a page that only pointed to `engine-comparison.md`, is removed.

## v0.0.129

Fixes for the `noir` commands. State hashes and replays don't change.

- Web and Android exports work for games with more than one Rust file. Only `main.rs` was copied before, so `mod enemy;` stopped the build (TOOLS-5). A game that also has a `src/lib.rs` gets an error that says to move the code.
- A headless run stops when the game inserts `Quit`, as a window does, and the result gives the real frame count. A replay whose game quits before its last checkpoint fails (TOOLS-6).
- A run from a saved game counts frames the same way everywhere. `--frames 120` from a save at frame 300 ends at frame 420, and replaying its recording ends there too. It used to run on to frame 720 and pass. A screenshot of a frame before the save is refused instead of silently skipped (CORE-3).
- `noir run --dump | head` still writes its result file. It used to panic (TOOLS-8).
- A `--record` path that can't be written fails before the run, not after it, and an earlier recording stays as it was if the run fails to start (TOOLS-19).
- `noir new` refuses `build`, `deps`, `examples` and `incremental`, which Cargo can't build (TOOLS-18).
- `noir mcp` answers batches of requests, and text that isn't UTF-8 gets an error instead of ending the server (TOOLS-13). After a request times out, its late reply is no longer given as the answer to the next one (CODE-7).
- Each running game saves its control-channel screenshots in its own folder, `noir-shots-<process id>`, so two games can't overwrite each other's (TOOLS-14).
- `agent.game_size` counts code in subfolders of `src` (TOOLS-12), and `prod.examples` says why an example failed (TOOLS-20).
- `tools/fetch-gltf-samples.sh` downloads a model again if the last download was cut short (TOOLS-17).

## v0.0.128

- The game pictures in the README load again. Four of them pointed at golden screenshots whose frame numbers changed when the replays were re-recorded. The README now uses its own copies in `docs/images/`, named after each game, so new recordings can't break it.
- The gates and CI check that every relative link and image in README.md and `docs/` points to a file in the repository, with the same letter case, since GitHub cares about case and Windows doesn't (`tools/check_links.py`).

## v0.0.127

- `Angle` is in the prelude with the other built-in components, so `use noir_core::prelude::*;` is enough to rotate things (NEW-1).
- A replay may ask for at most 10,000,000 frames, about 46 hours at 60 fps. A file asking for more is refused when it loads, instead of keeping a run going for years (SEC-5).

## v0.0.126

Fixes for saves, menus, particles and sound requests. State hashes and replays don't change.

- `save_game` always writes a file that loads. Two entities with one name, names like `Enemy 1`, line breaks in text, and infinite or NaN numbers used to save and then fail to load (CORE-4). Quoted text in a scene can now hold a line break as `\n`.
- Tiles changed during play stay changed after loading a save (CORE-5).
- Every `Angle` comes back exactly. About 1 in 12 changed by a rounding step before, which changed the state hash (CORE-8).
- Saves keep an emitter's `seed` and where it had got to, so a finished burst no longer goes off again on load (CORE-11, PLAYBACK-12).
- An `Emitter` with `on=false` holds its burst until it is turned on (PLAYBACK-13).
- A slider follows the mouse from the press until the button is let go, so a quick drag reaches the end and never changes the slider next to it (PLAYBACK-5). A click on overlapping widgets goes to the one on top (PLAYBACK-8).
- `Rng::range_f32` never returns its upper bound (CORE-12).
- A sound with a NaN volume or pan is silent or centered. It used to garble everything playing with it and make the result file invalid JSON (PLAYBACK-20, TOOLS-15).

## v0.0.125

- The arcade example uses `Again`, so every built-in component appears in an example again (`prod.examples`).
- End-of-game messages no longer cover the player. Loop's FINISH and Block Hop's YOU MADE IT sit in the upper part of the screen. Pong shows YOU WIN or CPU WINS in a banner above the middle, so both final scores stay where they are. Those three replays are re-recorded with the same inputs, and their last goldens show the new layout.
- The README's exam score is current (95 of 97), and the docs say what Linux and macOS support means: CI builds and tests both without a window, and their hashes match Windows. The feature tables mark macOS as partly supported.
- The gates fail when the README's exam score doesn't match the exam they just ran. Items that wait on CI for an uncommitted change count as passing.
- The [roadmap](docs/roadmap.md) has a mobile section: touch controls, the assets web and Android exports still leave out, then iPhone and iPad.

## v0.0.124

Fixes for the example games.

- Every game can be played again. Six of them stopped for good at the end screen: Pong, Breakout, Climb, Block Hop, Loop and Ring (PLAY-5). The prompt appears after a short wait, so a key pressed in the last moment no longer skips the end screen (PLAY-17). A new arcade piece, `Again`, does this for any game.
- Ring's blaster fires on the frame you press, then every 15 frames while you hold. It used to fire only on frames that divide by 15 (PLAY-1). Health stops at 0 (PLAY-2), each bot bites on its own clock, and the bots no longer merge into one.
- In Breakout the ball could slide up and down a side wall forever. The paddle had aimed it into a wall it already touched, and the wall took all its sideways speed. `Bouncer` balls now come back off that wall.
- Breakout's ball stays below the score line (PLAY-15) and never flies almost flat (PLAY-16, the new `steep` field on `Bouncer`).
- Pong's computer meets each ball off its middle by a new amount, so a rally can't repeat forever (PLAY-11). "YOU WIN" no longer runs into the score (PLAY-3).
- In Block Hop, up moves away from the camera, and diagonals are no longer 41% faster (PLAY-9).
- In Loop, a kart that strays too far goes back to its last gate instead of stopping at an invisible wall (PLAY-10). The gate posts stand on the ground, and the grass reaches the horizon (PLAY-19).
- In Crossing, a hop stops at the side of the screen instead of costing a life (PLAY-8), and traffic keeps moving behind the end screen (PLAY-7).
- In Drift, rocks and the ship leave the screen fully before they come in on the other side (PLAY-22), and the dot in front of the ship stays with it on the end screen (PLAY-6).
- A new round of Swarm or Drift keeps the speeds set in the scene (PLAYBACK-9), and games skip an entity that is missing a component instead of crashing (CODE-12).

All 11 exam replays are new recordings. The bots that played Pong, Breakout, Drift and Block Hop played again; the other seven use the same inputs as before.

## v0.0.123

Two commits carry this number: e6112f1, the state hash changes, and 593764b, the sound fixes.

The state hash covers more of the state, so all pinned hashes and the 11 exam replays change once.

- The hash includes the random number generator's state, and each tilemap's legend, solid characters and a short hash of its tiles. Two runs that drew different random numbers, or changed one tile, used to hash the same (CORE-7).
- Two component types with the same name are refused when the second is registered, instead of one silently replacing the other. The state dump also breaks a tie between equal names by the full type name, so the hash can't depend on registration order (CORE-2).

The 11 exam replays are re-recorded with the same inputs, and only their checkpoint hashes changed. Every game still reaches its goal on the same frame. The seed-42 sample hash is now `0a142e7d1d8679a8`, the exam's ball pit is `210dc089904c9872`, and the physics crate's pinned 100-ball hash is `a1bdd7cb1b8e1332`.

Sound fixes, each with a test that failed before.

- Sounds are clean on devices that don't run at 48 kHz, such as most 44.1 kHz headphones. The mixer picked the nearest sample, which added a hiss; it now blends the two around it (PLAYBACK-7).
- Looping Ogg music has no gap at the loop point. The engine played the encoder's padding at the end of the file (PLAYBACK-16).
- Surround Ogg files play their front right channel on the right. It played the center channel before (PLAYBACK-17).
- Looping a clip only a few samples long no longer crashes on a low-rate device (CODE-15).

## v0.0.122

3D cameras with `Orbit` or `FirstPerson` are aimed when the scene loads. Before, frame 0 was drawn before the first step had aimed them, so it looked from the camera straight at the origin: Ring showed only floor, and the kart and 3D platformer started at odd angles. Every step aims these cameras again, so state hashes and replays don't change. The frame-0 goldens for Ring, Kart and the 3D platformer are re-recorded, and they now show the arena, the track and the platforms.

## v0.0.121

The control channel answers in under a millisecond. On Linux each request took about 44 ms, because a reply went out in two pieces and the second waited for the client to acknowledge the first. A bot that steps a game frame by frame now runs over 100 times faster.

The known issues page says why tall stacks still sink a little (TEST-10). Contacts stiff enough to stop it make a pile of 500 balls burst apart, and 18 of them left the exam's pit.

## v0.0.120

`core.cross_os`, `platform.linux` and `platform.macos` count a passing CI run. On another OS, the exam asks GitHub's public Actions API for the CI run of the commit that's checked out and reads its jobs: `test (ubuntu-latest)`, `test (macos-latest)` and `same hashes on every OS`. With uncommitted changes, no CI run for the commit, or a run still going, an item fails as not run, so an old green run can't stand in for new code. The gates skip `core.cross_os`, because CI only runs after a push.

## v0.0.119

The new rendering tests open one GPU device at a time. On Linux in CI the test program crashed while many devices were open at once, which a game never does.

## v0.0.118

The glTF loader passes the stricter lints in Rust 1.100, which failed CI on v0.0.117. Nothing else changes.

## v0.0.117

Rendering fixes, from the bug council and the v0.0.94 review.

3D scenes:

- A window that isn't the shape of `view` shows more of the scene instead of stretching it (RENDER-1).
- A camera can look straight down or up. It used to draw nothing (RENDER-2). The arena game's golden image for frame 0 had recorded that empty view, and now shows the floor.
- See-through meshes show what is behind them, whatever the order in the scene file (RENDER-3).
- A mesh with a negative `Scale` is no longer drawn inside out (RENDER-6), and one with a scale of 0 is lit like any other (CODE-16).
- Saving a sky image or a model swaps it in while the game runs (RENDER-15).

glTF models:

- A sword or hat attached to a joint moves with it (RENDER-4).
- Vertex colors, double-sided, cut-out and see-through materials, texture transforms, and wrap and filter modes are read (RENDER-8, 9, 11, 12, 16).
- Models without normals get flat faces instead of being lit as if every face pointed up (RENDER-7).
- Files that require `KHR_mesh_quantization` or `KHR_texture_transform` load (RENDER-10).
- A file with looped nodes or triangles that use missing vertices gets an error (CODE-19). Looped nodes used to hang the game.

2D and screenshots:

- Black-and-white PNGs load (RENDER-5).
- TrueType text stays sharp when the camera zooms, and text that grows or shrinks no longer stalls the game (RENDER-13, RENDER-17).
- `Layer` works on anchored sprites (RENDER-14).
- Screenshots of a scene that isn't 16:9 show it the way a 16:9 window would, not squashed (RENDER-18).

## v0.0.116

A [roadmap](docs/roadmap.md) for after the bug fixes: faster rebuilds, more safety checks, a step-by-step move to Rattle, then optional graphics work (temporal anti-aliasing, DLSS and FSR upscaling, ray tracing). A new [docs index](docs/README.md) links every page.

## v0.0.115

The quit reply over the control channel always arrives. A game started with `--control` could exit before its server thread had written the reply to `quit`, so the client saw a closed connection or, on Windows, a reset. That made CI fail at random on macOS and Windows. The game now waits, for up to two seconds, until the reply is written (TOOLS-4). A new test quits 200 games in a row and checks every reply.

`noir mcp` copes with a game that has gone away. `noir_quit` lets go of the game even when it gets no reply, a closed connection is dropped at once, and `noir_launch` starts a new game when the last one has already exited, instead of saying one is still running (TOOLS-1).

## v0.0.114

Fixes from the bug-hunting council and the older review.

- `noir exam --only` with a prefix that matches no item now fails with exit 2 instead of running nothing and passing (TOOLS-9).
- `stability.fuzz` mutated a replay sample that never parsed, because it spelled the key `checkpoint-every`. It now uses `checkpoint_every` and checks that both samples parse before it starts (TOOLS-10).
- `noir export` copies the whole game folder, subfolders and linked folders included, and leaves out only the build, source and exam files. It used to copy one level of five named folders (TOOLS-2, TEST-3).
- An export then starts the exported game headless from another folder and fails if it doesn't load (TOOLS-2).
- A second export removes the files the first one wrote, using a list it keeps in `.noir-export`, and never ships `bindings.txt`. It also overwrites read-only files (TOOLS-7, TOOLS-16).
- The export picks the game's `src/main.rs` binary, not the last executable Cargo built, which could be a helper from `src/bin` (TOOLS-3).
- `bench.export` also exports a copy of the game with an image, a sound and a level in nested folders, checks they all arrive, and runs the result from another folder. Before, the exam games had no asset folders, so an export that copied none still passed (TOOLS-11).
- A prefab's own `include` lines and `file=` paths are read relative to the prefab, not the top scene (TEST-2).

## v0.0.113

A character slides over flush floor tiles instead of jamming on the seams (PHYSICS-2), in 2D and 3D. A `fixed_rotation` box sinks a hair into the floor, so the next tile's side used to act like a wall. Contacts that only catch such a corner are now dropped, and real walls and ledges still stop it.

The known issues page is clearer about overlapping bodies. They aren't pushed through a fixed floor, as the earlier review said (TEST-6): they shoot apart and can slide off its edge. Two smaller physics limits from that review are now listed too, sinking stacks (TEST-10) and very fast kinematic bodies (TEST-23).

## v0.0.112

2D and 3D bodies follow what the game does to them. This fixes the first batch of physics bugs from the new bug hunt.

- A save made on the frame a body is despawned loads again (PHYSICS-1). It used to fail, or hand the dead entity's body to a new one. Saves also keep that frame's contacts (PHYSICS-12), and a save whose bodies don't match its solver is an error (CODE-8).
- `Angle` turns a 2D collider, so a tilted box is a ramp (PHYSICS-4). Joints made between turned bodies start where the bodies are (PHYSICS-11).
- A sensor notices a kinematic player (PHYSICS-3). Despawning a touching entity reports that the contact stopped (PHYSICS-8).
- A fixed body moved away and back blocks where it stands (PHYSICS-5). Removing a `Joint`, `Body` or `Collider` takes effect (PHYSICS-6, PHYSICS-13), and so do edits to a `Body` or `Collider` while the game runs (CODE-13). Changing `Gravity` wakes resting bodies (PHYSICS-7).
- Game over stops every `Bouncer` (PHYSICS-9), a `Counter` can't step past `end_at` (PHYSICS-10), and a `Clamp` with its limits the wrong way round no longer crashes (PHYSICS-14).
- `HitSound` pans by the camera and the scene's `view` instead of assuming a 320-wide screen (PLAYBACK-15).
- `tilemap::solid` and `hits` work for a single point on a tile edge (PHYSICS-15), skip a byte-order mark (PHYSICS-16) and only look at tiles the map has (CODE-9).
- Zero or negative collider sizes, density and tile size, and negative friction or bounce, are scene errors (TEST-9).

`crates/noir_physics/tests/bodies.rs` checks each of these. All 11 game replays still match.

## v0.0.111

A replay file whose checkpoints aren't on its `checkpoint_every` grid is refused with an error (CODE-5). A run hashes its state only on those frames, so a checkpoint at frame 0 or between grid frames was never compared, and a replay with made-up hashes there passed with exit 0. A new test checks both cases.

## v0.0.110

Simulation trigonometry gives the same bits on every OS. CI on Linux replayed Pong and Breakout differently from Windows (Pong diverged at frame 2520, Breakout at 240), because `f32::sin` and `f32::cos` call the platform's math library, and each OS rounds a little differently. The new `noir_core::math` module (`sin`, `cos`, `atan2`, `hypot`, also in the prelude) uses the pure-Rust `libm` crate instead. The paddle bounce, particle spray, 3D camera controls and the Arena, Drift and Loop games now use it. On Windows every game replay still matches its recorded checkpoints.

## v0.0.109

Bad numbers in sound and scene files give an error instead of crashing or hanging the engine.

- CODE-2: a WAV or Ogg file whose sample rate is outside 1,000 to 768,000 Hz is refused with a message. A rate of 0 used to panic with "capacity overflow", and a rate of a few Hz would have stretched a short file into gigabytes. A WAV that claims more than 32 bits per sample is refused too.
- CODE-3: an `Image` sheet with a huge `cols` x `rows`, such as 65536 x 65536, picks its cell in 64-bit math. The product used to wrap to 0 and divide by zero.
- CODE-4: `Emitter rate` must be 0 to 1,000,000 a second and `burst` 0 to 250,000. One emitter never keeps more than 250,000 particles alive, even when a game sets a bigger rate in code, and a frame's new particles are spawned in one step, so `rate=1e30` no longer loops for ever.

Each one has a test that failed before the fix. Zero or negative physics values are still accepted and stay in the known issues.

## v0.0.108

Saving no longer adds quotes to text fields (CODE-1). Text fields of components declared with `scene_component!` came back from every save with one more layer of quotes, and an empty field saved as `""` wrapped in more quotes, so some saved scenes would not load. The scene writer now quotes each value exactly once, for `save` and `save_game` alike. A new test saves and loads a scene three times and checks that the text stays the same.

## v0.0.107

NoirEngine now holds about 313,000 moving sprites at 60 fps in a window, up from about 79,000. The sample's systems run over the packed component arrays with `World::join_mut` instead of looking up each entity by id, which cut a frame's simulation at 79,000 sprites from 6 ms to 0.5 ms. The renderer keeps its sprite and instance lists between frames instead of allocating them again (2.7 ms to 1.1 ms), and `World::state_hash` hashes the dump as it writes it instead of building the whole string first. The sample's state hash is unchanged.

The sprite benchmark now finds each engine's real limit instead of doubling the count: every engine runs in a 640x360 window with vsync off, and a count holds if the 95th-percentile frame stays under 16.7 ms for 10 seconds. A binary search narrows it to within 1%. NoirEngine (median of five: 313,125) and Bevy (81,000) were searched five times. `NOIR_BENCH_BOXES=N` starts the sample with N boxes, and `NOIR_BENCH_STATS=1` opens a 640x360 window without vsync and prints frame-time percentiles when the run ends.

The charts use softer colors. NoirEngine stays orange, the other engines are muted greys and earthy tones, and the winning row sits on a light warm-grey band with a "★ best" tag. The README has a short feature table, and the comparison page links to the full one. Unreal's web export is listed as experimental (source build only).

CI checks out the code with plain git, because `actions/checkout` cannot fetch the SHA-256 object names this repository uses.

## v0.0.106

A new page, `docs/feature-comparison.md`, compares NoirEngine's features with Godot, Bevy, Fyrox, Unity, Unreal, GameMaker, Defold and Phaser. It covers 2D, 3D, building a game, platforms, and AI agents and testing, and it shows what NoirEngine lacks as well as what it has.

## v0.0.105

Every chart says which way is better in a blue badge at the top right, "↓ Lower is better" or "↑ Higher is better". The winning bar is green and tagged "★ best", every one of them on a tie. NoirEngine's bar keeps a bold label and an orange outline, so it stands out whether it wins or not. The README and comparison tables put the same arrow after each metric's name and mark the best value in each row in bold with a ★.

A CI workflow builds and tests the engine on Linux, macOS and Windows on every push to main. Each runner runs the exam's determinism, replay, physics, platform and game items, records the seed-42 and ball-pit hashes, and a last job checks that all three OSes reached the same ones. The runners have no GPU: Linux uses Mesa's lavapipe, Windows uses WARP and macOS uses the runner's Metal device.

## v0.0.104

The engine comparison now covers six engines, with charts. Unity 6.7 and Unreal 5.9 joined Godot, Bevy and Fyrox, and NoirEngine was measured again at v0.0.99 on a quiet machine. `docs/bench/results.json` holds every number with versions and machine specs, and `tools/bench_charts.py` draws one SVG chart per metric into `docs/bench/charts/`. NoirEngine uses the least memory, starts fastest and ships the smallest Windows export, but builds from scratch more slowly than Unity or Unreal, and Unity's web build and script rebuild beat it.

The README is shorter: what the engine is, the games, the comparison charts, a diagram and the install steps. The command details, control channel, MCP, web and Android builds and the exam scorecard moved to `docs/guide.md`, with the bench numbers there updated to this version's exam run.

## v0.0.103

Anyone can install the engine from the README. The quick start now covers getting the code, installing the `noir` command and playing the sample. Notes about the development PC and its tools are gone from the docs, and the Rattle build asks for your own checkout path. Android exports use the package name `noirengine.game.NAME` instead of one with the maintainer's name, so an exported game installs as a new app beside an older export.

## v0.0.102

Scene paths follow the same rules on every OS. On Linux and macOS, `..\secret.txt`, `C:/Windows/x.png` and `\\server\share` used to pass the check, because there a backslash isn't a separator and a drive letter is just part of a name. A game folder moves between machines, so the check now treats `\` as a separator and refuses any `:` everywhere. The two `noir_cli` tests that failed on Linux pass again.

## v0.0.101

The repository no longer carries the maintainer's local tool settings. The engine doesn't use them, and nothing changes for games.

## v0.0.100

The docs match the engine again. The README gives both recent exam scores with their versions, names the packages a Linux build needs (`libudev-dev` was missing), and links to a new list of known issues. The engine comparison no longer says there is no audio or UI, and it says which versions its numbers come from. Paths from the development PC are gone from the Rattle README and the development settings.

## v0.0.99

The control channel can't be used to write files elsewhere or be driven from a web page. A `screenshot` request now names a file inside `noir-shots` in the system temp folder, and the reply gives its full path. An absolute path or one with `..` is refused, so a client can no longer overwrite a game's images or any other PNG. A connection whose first line is an HTTP request, as a web page's `fetch` to the port sends, is closed before any line of it runs. A request line over 1 MB closes the connection instead of growing memory. The `core.control` exam item tries all three.

## v0.0.98

A scene can only read files inside its own folder. Image, tilemap, font, mesh, sky and LOD paths, includes, and the buffer and image files a `.gltf` names must be relative paths with no `..`, drive or leading `/`. Anything else is an error when the scene loads, before the file is opened. Before, a downloaded scene, prefab or model could read any file the player could, through paths like `../../secret` or `C:/Users/...`. The `core.errors` exam item tries six such paths and needs all six refused.

## v0.0.97

A game sets its own window. The new scene setting `window title="Block Hop" w=1280 h=720 fullscreen=true vsync=false` gives the title bar's text, the size, borderless fullscreen and whether frames wait for the display. Every field is optional, and a scene without the line opens as before. The web and Android player use the title too. All 11 games now open with their own names. The `platform.windows` exam item opens a 640x360 window without vsync and a fullscreen one, and reads back the title, size and mode each really got.

## v0.0.96

Games can bind Escape and F1 to F12. A scene that says `bind pause Escape` gets a `pause` action on Escape, so it can open its own pause menu or ask before quitting. Escape still quits a scene that doesn't bind it. Game code ends the game by inserting the new `noir_core::input::Quit` resource. The `input.keyboard` exam item checks all three cases.

## v0.0.95

3D save games keep their motion. `save_game` now writes the 3D solver's state as well as the 2D one, so a cube saved in mid-fall or mid-tumble keeps its velocity and lands the same way after loading. Before, every 3D body restarted at rest and a loaded game went off course on its first frame. The `scenes.save_game` exam item now also saves a 3D scene mid-fall and checks that it still matches 240 frames on.

## v0.0.94

The exam's timed items hold up on a busy machine. When an item with a time bar misses it, the exam waits two seconds and runs it once more, and it must meet the same bar on that second run. Load that lasts the whole run still fails it. The metric then shows both runs. The bars are unchanged. This covers entity update, physics steps, glyphs, frame time, startup, scene open time, particles, instancing, tilemaps and the agent rebuild time.

## v0.0.93

A new `Scale` component stretches a 3D mesh along its own x, y and z axes, on top of `Transform scale`. Normals are corrected so stretched faces light properly, and culling allows for the largest axis. `Scale` is a separate component rather than new `Transform` fields, so existing scenes and their recorded replays keep their state hashes. The `3d.meshes` exam item checks that a cube with `Scale x=3 z=5` draws three times as wide as tall.

## v0.0.92

Meshes outside the camera's view still cast shadows when their shadow can reach the screen, so shadows no longer pop in at the screen edge. A culled mesh is kept as a shadow-only caster if, swept along the sunlight, it can reach the view and it lies inside a shadow cascade's box. The main pass skips those meshes and the shadow pass draws them. The `3d.culling` exam item now puts a cube above and behind the camera and checks that its shadow darkens the middle of the picture.

## v0.0.91

Saving a prefab file reloads the scenes that include it, nested prefabs too. Hot reload used to watch only the main scene file. The `core.hot_reload` exam item now edits a prefab and checks that the scene picks up the change.

## v0.0.90

The mouse position now follows a scene's `Camera2d`. It used to ignore the camera's position and zoom, so with a camera the pointer could miss what was drawn under it by 20 world units or more. `noir_render::screen_to_world` does the mapping, and the window uses it. The `input.mouse` exam item now draws a target with a zoomed, offset camera in 640x360, 1200x300 and 300x600 windows and checks that its pixels map back to its world position.

## v0.0.89

glTF base color textures are sampled per pixel, with mipmaps, instead of once per vertex. A low-poly model such as the 12-triangle BoxTextured now shows its whole texture rather than a blur of corner colors. Each run of triangles that shares a texture draws with it, and textures too big for the GPU start at the first mip level that fits. The glTF exam item checks that BoxTextured shows its logo's edges.

## v0.0.88

glTF models read JPEG base color textures as well as PNG ones, so CesiumMan and the DamagedHelmet draw in their own colors. The decoder is zune-jpeg.

## v0.0.87

Web and Android exports now include the game's own Rust code, so all 11 exam games export, not just Breakout. Scenes in the players also take the keys their `bind` lines name. The exam plays every game in the browser and on the emulator and compares state hashes with the desktop build. On Android it only ever installs onto an emulator, never a connected phone.

## v0.0.86

`noir export GAME --web` and `--android` package a game for the browser player or as an APK. The Android player now plays the `main.scene` inside its APK, and the web page plays the `main.scene` beside it when there's no `?scene=`. Two new exam items, `platform.android` and `platform.export`, check that Breakout's APK reaches the same state hash on the emulator as on Windows and that each export runs.

## v0.0.85

Add `examples/`: 13 small scenes, one per feature, that between them use every built-in component. The exam now runs each one and fails if a component has no example.

## v0.0.84

Add Ring, an FPS arena and the last exam game: clear a wave of six bots with a hitscan blaster before they wear you down.

## v0.0.83

Add Loop, a kart racer: three laps of a square track through four gates, with a chase camera behind the kart.

## v0.0.82

Add Block Hop, a 3D platformer and the first 3D exam game: hop across floating blocks to the gold one, with an orbit camera following the ball.

## v0.0.81

Add menu widgets (`Button`, `Slider` and `List`) that work with the mouse, keys and gamepad, and TrueType or OpenType fonts through `Text font=`, with the pixel font filling in for missing characters. glTF models now take their color from PNG base color textures, and a file that needs Draco or another unsupported extension fails with its name. A lost GPU no longer takes the game down: the window opens a new device and carries on. Every public API item now has docs, and the build fails without them.

The exam gains a one-hour soak test (run with `NOIR_SOAK=1`), a browser run of the web build that must match native state hashes, a GPU-loss and minimize test, and seven Khronos sample models (`sh tools/fetch-gltf-samples.sh` downloads them).

## v0.0.80

Fit the view to the window's shape instead of stretching it, and add `Anchor`, which pins a sprite or text to a screen edge for HUDs.

## v0.0.79

Keep golden screenshots for every exam game and compare fresh ones against them in the exam. `NOIR_BLESS=1` writes new ones.

## v0.0.78

Draw each text glyph as one sprite from a font sheet kept in the atlas, in place of a rectangle per run of pixels. 20,000 glyphs now take 1.9 ms a frame, down from 12.9 ms.

## v0.0.77

Keep LF line endings in shell scripts on every checkout, so `scripts/gates.sh` runs on Windows too.

## v0.0.76

Add `scripts/gates.sh`, which runs every pre-commit check, including a web build, so a broken web target fails before it ships.

## v0.0.75

Pack a scene's images and plain sprites into one texture atlas, so 10,000 sprites over 8 images draw in a single batch instead of one per texture change. Also fix the web build, which had stopped compiling at v0.0.40 because an image id overflowed 32-bit `usize`.

## v0.0.74

Add gamepad buttons and sticks, read with gilrs and recorded in replays. `Move` follows the left stick when no key is held.

## v0.0.73

Load Ogg Vorbis sounds from `sounds/` as well as WAV.

## v0.0.72

Time a clean release build of a game, and leave the GL backend out of Windows builds, which cut that build from 126 s to 115 s.

## v0.0.71

Count live heap bytes in `noir`, and check memory stays flat over 10,000 spawn and despawn cycles.

## v0.0.70

Add this changelog, and an exam check that every release has an entry.

## v0.0.69

Reload images and sounds while a game runs.

## v0.0.68

Check images when a scene loads and say what is wrong.

## v0.0.67

Move the input docs to their own page.

## v0.0.66

Let players rebind keys and keep the bindings.

## v0.0.65

Benchmark 2,000 physics boxes.

## v0.0.64

Fuzz the ECS against a reference model.

## v0.0.63

Let scenes include prefab scenes and override their fields.

## v0.0.62

Save and load a running game, physics included.

## v0.0.61

Add revolute, prismatic and fixed joints.

## v0.0.60

Add 2D raycasts and box casts.

## v0.0.59

Light 2D sprites with point lights.

## v0.0.58

Add a 2D follow camera with zoom, bounds and shake.

## v0.0.57

Order 2D sprites by Layer, with optional y-sort.

## v0.0.56

Turn sprites by their Angle.

## v0.0.55

Play skinned glTF animations with a Skeleton component.

## v0.0.54

Document PBR materials and the new exam score.

## v0.0.53

Shade 3D surfaces with glTF metallic-roughness PBR.

## v0.0.52

Add HDR, bloom, tone mapping and MSAA for 3D scenes.

## v0.0.51

Add a sky that shows behind 3D scenes and lights them.

## v0.0.50

Add cascaded sun shadows.

## v0.0.49

Swap meshes for cheaper ones by camera distance.

## v0.0.48

Cull built-in 3D shapes outside the camera's view.

## v0.0.47

Add point and spot lights.

## v0.0.46

Add deterministic 3D physics on Rapier 3D.

## v0.0.45

Add orbit and first-person 3D cameras.

## v0.0.44

Load glTF models as meshes.

## v0.0.43

Start the 3D renderer with built-in meshes, a camera and a sun.

## v0.0.42

Add particle emitters.

## v0.0.41

Add Animation, which plays sprite-sheet cells at set frame times.

## v0.0.40

Draw PNG images and sprite-sheet cells on sprites.

## v0.0.39

Add tilemaps loaded from text files, with per-tile collision.

## v0.0.38

Add Climb, a platformer exam game.

## v0.0.37

Add Drift, an Asteroids-style exam game, and arcade::stop.

## v0.0.36

Add Crossing, a Frogger-style exam game.

## v0.0.35

Add Swarm, an invaders-style exam game, and shared score helpers.

## v0.0.34

Add Runner, the fourth exam game.

## v0.0.33

Open a game window in about half a second.

## v0.0.32

Compare install size, open time, compile, export and FPS across engines.

## v0.0.31

Add noir export, and exam items for open time and export.

## v0.0.30

Add Flappy, the third exam game.

## v0.0.29

Add Breakout, the second exam game.

## v0.0.28

Add ready-made arcade pieces; Pong shrinks to 43 lines.

## v0.0.27

Measure what a game costs an agent to build.

## v0.0.26

Declare scene components in one line.

## v0.0.25

Double-click a game to play it.

## v0.0.24

Add Pong, the first exam game.

## v0.0.23

Make each game its own Rust crate.

## v0.0.22

Add key bindings, held keys and the mouse.

## v0.0.21

Add sound: effects, music and a log tests can check.

## v0.0.20

Build and run the Android player, and fix WebGPU colors.

## v0.0.19

Make per-entity updates 28 times faster.

## v0.0.18

Grow noir exam into the full production checklist.

## v0.0.17

Add a browser and Android player with touch input.

## v0.0.16

Add experimental Rattle versions of the RNG and bounce rule.

## v0.0.15

Add Dependabot for weekly Cargo dependency updates.

## v0.0.14

Add text in a built-in pixel font.

## v0.0.13

Add deterministic 2D physics on Rapier.

## v0.0.12

Give noir.exe the NoirEngine icon on Windows.

## v0.0.11

Show the logo in the README, game window, noir --help and MCP server info.

## v0.0.10

Add the NoirEngine logo.

## v0.0.9

Add text scenes, noir new and live scene reload.

## v0.0.8

Add noir exam, a scorecard of what the engine can do.

## v0.0.7

Let scripts and AI agents drive a running game.

## v0.0.6

Add a 2D sprite renderer, a game window and headless screenshots.

## v0.0.5

Add replays, checkpoint hashes, result files and queued spawns.

## v0.0.4

Update project description in README.

## v0.0.3

Set writing rules for the docs.

## v0.0.2

Add project tooling.

## v0.0.1

Add core ECS, headless noir CLI, README and NOTICE.
