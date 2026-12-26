# Rules with thousands of things

Two games whose rules have much to do in every frame:

- **chase**: 10,000 enemies walk toward the player.
- **horde**: the same with 2,500 flying shots. A shot hurts every enemy within 8 units. Dead enemies and spent shots are replaced, and the score goes up.

[bench/engine](../engine/README.md) plays them along with the sample games.

Up to v0.0.355 the same games were here in Rust too. On 23 December 2026, on a Core i7-14700K, the rules of chase took 0.017 ms a frame in Noira, 0.049 in ordinary Rust and 0.005 in Rust tuned by hand. Those of horde took 0.181, 0.315 and 0.142 ms.
