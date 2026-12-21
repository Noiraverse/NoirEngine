# What a game costs an agent

NoirEngine is meant to be cheap for an AI agent to build games with. This
page tracks what each exam game cost to make, so changes to the engine can
be judged by whether the next game costs less.

`noir exam` checks three of these numbers on every run (the `agent` items):

| Item | Pass bar | Now |
|---|---|---|
| `agent.game_size` | every finished game under 200 lines of its own Rust | Pong 43, Breakout 74, Flappy 105, Runner 113, Swarm 190, Crossing 146, Drift 196, Climb 111, Block Hop 123, Loop 80, Ring 93 |
| `agent.api_size` | `docs/api.md` under 16 KB, about 4,000 tokens | 10.0 KB |
| `agent.rebuild` | a game rebuilds in under 10 s after a code change | 2.4 s |

## Per game

Lines count non-blank lines in the game's `src/`. Token counts are my
estimates of what the agent read and wrote, not measured numbers.

| Game | Version | Lines of Rust | Scene lines | Build and run rounds | First build | Rebuild | Time from `noir new` to a passing exam item | Tokens (estimate) |
|---|---|---|---|---|---|---|---|---|
| Pong | v0.0.24 | 222 at first, 172 after v0.0.26, 43 after v0.0.28 | 58 | 4 | about 20 s (engine already built) | 2.4 s | about 25 minutes | about 60,000 |
| Breakout | v0.0.29 | 74 | 50 | 4 (two were compile errors) | about 15 s | about 2.5 s | about 12 minutes | about 30,000 |
| Flappy | v0.0.30 | 125 | 20 | 5 builds, 5 bot runs (one clippy error, no compile errors) | about 3 s | about 2.4 s | about 3 minutes | about 25,000 |
| Runner | v0.0.34 | 132 | 23 | 2 builds, 4 bot runs (no compile errors) | about 3 s | about 2.7 s | about 2 minutes | about 20,000 |
| Swarm (invaders) | v0.0.35 | 193 (224 before the shared helpers) | 39 | 3 builds, 2 bot runs (one clippy error) | about 3 s | about 2.6 s | about 4 minutes | about 25,000 |
| Crossing (frogger) | v0.0.36 | 146 | 62 | 2 builds, 2 bot runs (no compile errors) | about 3 s | about 2.6 s | about 2 minutes | about 20,000 |
| Drift (asteroids) | v0.0.37 | 196 (203 before `arcade::stop`) | 28 | 3 builds, 1 bot run (no compile errors) | about 3 s | about 2.6 s | about 2 minutes | about 20,000 |
| Climb (platformer) | v0.0.38 | 111 | 84 | 3 builds, 4 bot runs (no compile errors) | about 3 s | about 2.4 s | about 2 minutes | about 20,000 |
| Ring (FPS arena) | v0.0.84 | 93 | 307 (240 of them wall blocks) | 3 builds, 2 bot runs (two compile errors) | about 3 s | about 2.5 s | about 10 minutes | about 20,000 |
| Loop (kart racer) | v0.0.83 | 80 | 208 (176 of them road tiles) | 1 build, 2 bot runs (no compile errors) | about 3 s | about 2.5 s | about 10 minutes | about 20,000 |
| Block Hop (3D platformer) | v0.0.82 | 123 | 52 | 1 build, 1 bot run (no compile errors) | about 3 s | about 2.5 s | about 10 minutes | about 25,000 |

Breakout cost about half of Pong. The arcade pieces covered the ball, paddle, bricks, score, lives and game over, so its code is only no gravity and the brick wall. Its bot used the new `watch` field on `step`, one request per frame, and cleared the wall in 2 seconds. Pong's bot, at three requests per frame, took minutes.

Flappy was the first game built with a token tool switched on (TokenEconomizer, see below). None of the arcade pieces fit a gravity game, so its code does the flap, the pipes, scoring and the crash itself, which is why it has more lines than Breakout. Most of the time went into the bot, not the game: the control channel's `query` only reads `Position` and `Velocity`, so the bot read the full state dump every frame to find the next gap, and it took four tries to aim at the nearest pipe instead of the first one in entity order.

Runner reused Flappy's shape almost line for line: a component on the player, obstacles spawned from code, a hand-written box test and a restart. Most of that time went into the bot. Its first version let go of the thrust too late and overshot, so it now predicts where the player would stop. The two games now share about 40 lines (restart, score text, box test and scrolling obstacles), which makes a "scroller" arcade piece the next saving for this kind of game.

Swarm was the first game to fail `agent.game_size`, at 224 lines. Its marching wave, one-shot rule, bombs and lives don't map onto the arcade pieces. The fix was to move what three games had each written for themselves into the engine: `set_text`, plus `arcade::count` and `arcade::set_count` for counters. That brought Flappy to 108 lines, Runner to 116 and Swarm to 193, and every replay still matches. A grid spawner and a scroller piece are the next obvious savings.

Block Hop, the first 3D game, is Climb's controller with a third axis: blocks are uniformly scaled cubes in the scene, and an `Orbit` camera follows the ball. Its bot was a Python copy of the movement rules that wrote the replay inputs directly, which worked first time. The control channel's `query` can't read `Transform`, so a live bot would have had to parse dumps.

Loop drives a kart around a square track of gates. Its bot steered live over the control channel, reading the kart's `Transform` from the `state` dump each frame, and finished three laps on its first run. Most of the scene is 32 road tiles, since `Mesh` scale is uniform: a stretched box or a road piece would cut that to a few lines.

Ring leans on the engine's `FirstPerson` for walking and turning, so its code is only the hitscan shot, the bots and the win and loss. The first screenshot showed the camera sitting on a bot, because `Camera3d` defaults to z=10 and the scene only set y. The bot turned toward the nearest enemy and fired when lined up, and it cleared the wave in 316 frames without taking a hit.

Crossing kept its lanes in the scene file: each `Lane` entity says how fast its cars or logs move and how far apart they are, and its own `Sprite` is their look. Adding a lane is four scene lines and no code.

Drift came in at 203 lines, just over the bar. Four games ended the same way, stopping everything and showing a banner, so that became `arcade::stop`. Drift is the closest to the limit because sprites can't rotate yet: the ship's heading is a separate dot, and turning, thrust and wrapping are all game code. Rotated sprites and a wrap-around component would save the most here.

Climb's level is all scene data: each platform, spike strip and the flag is a box tagged `Solid`, `Spike` or `Goal`, so changing the level needs no rebuild. The game code is the player's run, jump and box collision, including coyote time and a jump buffer. The bot took four runs, all spent on its route, not the game. The one game bug it found was a float rounding error that let the player snag on a platform it was resting under, fixed with a 0.01 margin.

Comparing Flappy with Breakout is rough at best, since they are different games. Flappy cost a little less, but that comes from a small game and a session that had already read the API guide, not from the tool.

## Token tools

Each tool gets one game, and stays only if it helps.

| Tool | Game | What it did |
|---|---|---|
| TokenEconomizer | Flappy, Runner, Swarm, Crossing, Drift, Climb | Nothing measurable yet. It records a tool catalog and learns facts from finished sessions, and it needs about three before it changes anything, so the first session runs as if it weren't there. Its first `toolprune refresh-catalog` also failed until the Claude CLI's folder was put on PATH. |

Where Pong's cost went:

- About 50 lines just made three components readable from the scene file. v0.0.26 replaced them with `scene_component!`, a few lines each.
- The bot that won the recorded match made 3 control requests per frame for 9,120 frames. It took a few minutes to run.
- Rules that most arcade games share were written from scratch: a ball that keeps its speed, goals, a score shown as text, and an end banner.

## What comes next

In order of what should save the most:

1. Done in v0.0.28: ready-made arcade components for a ball that keeps its speed, paddles, goals and bricks, counters for score and lives, game over, and on-screen limits. Pong went from 172 lines to 43.
2. Still to do: a grid spawner for bricks and invaders, so a wall of bricks isn't 40 hand-written scene entries.
3. Done in v0.0.29: `step` takes a `watch` list and returns those entities, so a bot needs one request per frame.
4. Recipes in `docs/api.md`: short task-first examples such as "make a paddle", "count a score" and "end the game".
