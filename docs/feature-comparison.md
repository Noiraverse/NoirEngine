# Features next to other engines

What NoirEngine v0.0.245 has and doesn't have, beside eight engines people already use. For speed, memory and build times, see [engine-comparison.md](engine-comparison.md).

**How to read the tables**

| Mark | Meaning |
|---|---|
| ✅ | Built in, or an official package |
| 🟡 | Partly there. The note under the table says what's missing |
| 🧩 | Needs an add-on from the community |
| ❌ | Not built in, or not mentioned in the sources below |

NoirEngine's column was checked against its code on 2026-12-23 and [known issues](known-issues.md). The others come from their official docs and source packages, read on 2026-12-22 and [listed at the end](#sources). They weren't tested by hand.

## At a glance

| Engine | Good for | Cost and license | You write | Visual editor |
|---|---|---|---|---|
| **NoirEngine 0.0.245** | Small 2D and 3D games written by AI agents | Free, Apache-2.0 | Text scenes, with rules in Noira or Rust | None, by design |
| **Godot 4.8** | 2D and 3D games of most sizes | Free, MIT | GDScript, C#, C++ | Yes |
| **Bevy 0.20** | Rust programmers who want full control | Free, MIT or Apache-2.0 | Rust | No |
| **Fyrox 1.0** | Rust games made with an editor | Free, MIT | Rust | Yes |
| **Unity 6.7** | Almost anything, mobile above all | Free up to $200,000 a year in revenue or funding, then a paid plan | C# | Yes |
| **Unreal 5.9** | Large, realistic 3D games | Free, then 5% of a game's revenue past $1 million | C++, Blueprint | Yes |
| **GameMaker 2026** | 2D games | Free for non-commercial use, $99.99 once to sell games | GML | Yes |
| **Defold 1.14** | Small, light 2D games, with some 3D | Free, no royalties; you can't resell the engine | Lua | Yes |
| **Phaser 4.3** | 2D games in the browser | Free, MIT | JavaScript, TypeScript | Separate app |

## 2D

| | NoirEngine | Godot | Bevy | Fyrox | Unity | Unreal | GameMaker | Defold | Phaser |
|---|---|---|---|---|---|---|---|---|---|
| Sprites and sprite sheets | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Tilemaps | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 2D lights | ✅ | ✅ | ❌ | ✅ | ✅ | 🟡 | ❌ | ✅ | ✅ |
| Particles | ✅ | ✅ | 🧩 | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| 2D physics | ✅ | ✅ | 🧩 | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |

- **Bevy:** it draws tilemap chunks, but reading map files and tile collision are up to you.
- **Unreal:** 2D sprites live in a 3D world, so they use the 3D lights and the 3D physics.
- **GameMaker:** 2D lighting means writing your own shader.

## 3D

| | NoirEngine | Godot | Bevy | Fyrox | Unity | Unreal | GameMaker | Defold | Phaser |
|---|---|---|---|---|---|---|---|---|---|
| Loads 3D models | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 | ✅ | ❌ |
| Realistic (PBR) materials | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ❌ | ✅ | ❌ |
| Skinned character animation | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ❌ | ✅ | ❌ |
| Bounced light (global illumination) | ❌ | ✅ | 🟡 | 🟡 | ✅ | ✅ | ❌ | ❌ | ❌ |
| 3D physics | ✅ | ✅ | 🧩 | ✅ | ✅ | ✅ | ❌ | ✅ | ❌ |

- **Bevy and Fyrox:** both use light baked in advance. Bevy also has a ray-traced option, Solari.
- **GameMaker:** 3D works, but you build the meshes and shaders yourself.
- **Phaser:** 4.3 has a small retro 3D world made of built-in shapes, with no model files or physics.

## Building a game

| | NoirEngine | Godot | Bevy | Fyrox | Unity | Unreal | GameMaker | Defold | Phaser |
|---|---|---|---|---|---|---|---|---|---|
| Switch levels while playing | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Spawn a saved object (prefab) while playing | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| Attach objects to each other | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 | ✅ | ✅ |
| Menus and UI | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| Gamepad | 🟡 | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ |
| Touch | ✅ | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ |
| Pathfinding | ✅ | ✅ | ❌ | ✅ | ✅ | ✅ | ✅ | ❌ | ❌ |
| Online multiplayer | 🟡 | ✅ | ❌ | 🟡 | ✅ | ✅ | ✅ | 🟡 | ❌ |

- **NoirEngine:** the UI has buttons, sliders and lists. Gamepads work on desktop and not yet in web games. Levels, prefabs, contacts, tweens, timers, pausing, saved progress and music work from the scene and from rules in Noira, without Rust. Pathfinding works around the solid tiles of tilemaps in 2D, and around and over everything fixed in 3D. Moving things don't block a way. Touch controls are made from a game's key bindings; they were tested in the Android emulator and in a browser that imitates a phone, not yet on a real one. Online play is for two computers that share one screen's view. There's no matchmaking or server, and web and Android games can't join.
- **Fyrox:** its input guide covers the keyboard and mouse only; gamepad and touch arrive as raw system events. It calls its own networking "quite basic".
- **GameMaker:** child objects share their parent's code and collisions, but don't move with it.
- **Defold:** it has sockets and HTTP. Keeping players in sync is up to you.
- **Phaser:** prefabs are classes you write, and buttons are built from clickable images and text.

## Where games run

| | NoirEngine | Godot | Bevy | Fyrox | Unity | Unreal | GameMaker | Defold | Phaser |
|---|---|---|---|---|---|---|---|---|---|
| Windows | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| Linux | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| macOS | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| Web | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| Android | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| iPhone and iPad | ❌ | ✅ | ✅ | ❌ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| Consoles | ❌ | 🟡 | ❌ | ❌ | ✅ | ✅ | ✅ | ✅ | ❌ |

- **NoirEngine:** CI builds and tests it on Linux without a window, and compares its state hashes with those from Windows. macOS did the same up to v0.0.216. Macs are paused, so there are no new downloads for them. The windowed and GPU checks run only on Windows so far. Web exports were tested in Chrome. In the Android emulator, exports draw the same images, fonts and models as the desktop and take touches. Android stays 🟡 because nobody has heard its sound yet.
- **Godot:** console versions go through partner companies for now. The Godot Foundation expects to offer its own tools in 2027.
- **Fyrox:** its docs say iOS might compile but hasn't been tested.
- **Unreal:** web export is new in 5.9 and experimental. It needs a source build and a C++ project.
- **GameMaker:** consoles need the Enterprise plan.
- **Phaser:** games run in the device's browser. A desktop or phone app needs a separate wrapper.

## AI agents and testing

| | NoirEngine | Godot | Bevy | Fyrox | Unity | Unreal | GameMaker | Defold | Phaser |
|---|---|---|---|---|---|---|---|---|---|
| Runs without a window | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| Official MCP server | ✅ | ❌ | ❌ | ❌ | 🟡 | 🟡 | ✅ | ❌ | 🟡 |
| Replays a recorded game and checks it plays out the same | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |
| Profiler | 🟡 | ✅ | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | ❌ |

MCP is the standard way for an AI agent to use another program.

- **NoirEngine:** its replays store a fingerprint of the whole game state at regular points and compare it on playback, and physics gives the same result on Windows, Linux and the web. Its profiler times each system, but not the GPU. A debug view shows colliders, names and times over the game.
- **Bevy and Defold:** neither has an official MCP server, but both let an outside program inspect a running game and send it input.
- **Unity and Unreal:** the MCP servers are in beta (Unity) and experimental (Unreal), and work through the editor.
- **GameMaker:** the new command-line tool connects to MCP and has Claude Code built in.
- **Phaser:** the MCP server is for the separate Phaser Editor. The engine itself ships 33 guides written for AI agents. Its windowless mode still needs a browser-like page.
- **Bevy:** it can record timings for outside profilers such as Tracy.

## What this means

NoirEngine is ahead on one thing: an agent can play a game, record it, and later check that it still plays out the same or still reaches its goal. The everyday tools for building a game are there now: levels, prefabs, contacts, tweens, timers, saved progress and touch. Online play has started, for two computers. It is still behind on bounced light, bigger online games, iPhones and consoles.

If you're choosing an engine today for a game you plan to sell, one of the other eight is the safer pick.

## Sources

- **Godot:** [feature list](https://docs.godotengine.org/en/stable/about/list_of_features.html), [command line](https://docs.godotengine.org/en/4.8/tutorials/editor/command_line_tutorial.html), [consoles](https://godotengine.org/consoles/)
- **Bevy:** the features and examples in the [0.20.1 package](https://crates.io/crates/bevy/0.20.1)
- **Fyrox:** [the Fyrox book](https://fyrox-book.github.io/toc.html), [supported platforms](https://fyrox-book.github.io/introduction/requirements.html), and the [1.0.1 package](https://crates.io/crates/fyrox/1.0.1)
- **Unity:** [6.7 manual](https://docs.unity.com/en-us/engine/6000.7/manual), [platforms](https://docs.unity.com/en-us/engine/6000.7/manual/platform-specific), [plans](https://unity.com/products), [MCP server](https://unity.com/blog/mcp-servers-game-development)
- **Unreal:** [5.9 release](https://www.unrealengine.com/news/unreal-engine-5-9-is-now-available), [2D](https://dev.epicgames.com/documentation/unreal-engine/2d-in-unreal-engine), [gameplay systems](https://dev.epicgames.com/documentation/unreal-engine/gameplay-systems-in-unreal-engine), [platforms](https://www.unrealengine.com/ai-info), [license](https://www.unrealengine.com/license), [MCP server](https://dev.epicgames.com/documentation/unreal-engine/unreal-mcp-in-unreal-editor)
- **GameMaker:** [plans and platforms](https://gamemaker.io/en/get), [physics](https://manual.gamemaker.io/lts/en/GameMaker_Language/GML_Reference/Physics/Physics.htm), [2D lighting](https://gamemaker.io/en/blog/realtime-2d-lighting), [3D](https://gamemaker.io/en/blog/making-3d-in-gamemaker-drive), [UI layers](https://manual.gamemaker.io/beta/en/The_Asset_Editors/Room_Properties/UI_Layers.htm), [command-line tool](https://respawn.outlookindia.com/gaming/gaming-news/gamemaker-launches-gmrt-brings-anthropics-claude-ai-to-game-dev) (press coverage)
- **Defold:** [manuals](https://defold.com/manuals), [product page](https://defold.com/product), [license](https://defold.com/license/), [AI agents](https://defold.com/manuals/ai-agents)
- **Phaser:** the code and guides in the [4.3.0 package](https://www.npmjs.com/package/phaser/v/4.3.0)

Spotted a mistake? Open an issue with a link to the docs that show it.
