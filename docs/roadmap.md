# Roadmap

The open bugs are on the [known issues](known-issues.md) page. Plans change, and each step is in the [changelog](../CHANGELOG.md) when it's done.

Since v0.0.356 the whole engine is written in [Noira](https://github.com/Noiraverse/Noira) and draws with [Noice](https://github.com/Noiraverse/Noice). It can't do everything yet that the engine in Rust could. This is the order of work:

1. **Changes while a game runs.** Saving a file builds the whole game again and starts it from the beginning. Only its rules should be built, and the score and the level should stay.
2. **Drawing.** Pictures for bumps, metal and glow on models, skies from a picture, and models with three kinds of packing. A test should compare what a window shows.
3. **For AI agents.** Drive a running game, look into it and time its parts, as `--control`, `noir mcp` and `--profile` did.
4. **Two players over the network.**
5. **Linux, phones and the web.** Noice needs windows there first.

After that come better lighting, smoother edges and, for graphics cards that have it, upscaling and ray tracing. All of that will be optional.
