"""Plays the same games in Noira, in ordinary Rust and in tuned Rust, checks
that all of them end in the same state, and prints how long a frame takes.

    cargo build --release
    python tools/bench_noira.py             # the rules, without a window
    python tools/bench_noira.py --window    # whole frames too, drawn in a window

Close other programs first. Every version plays in turn, round after round, and
the table shows the median round. --json FILE saves every number."""
import argparse
import json
import os
import platform
import statistics
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "bench", "noira")
TARGET = os.path.join(ROOT, "target", "bench")
EXE = ".exe" if os.name == "nt" else ""
GAMES = {
    "chase": "10,000 enemies walk toward the player",
    "horde": "10,000 enemies, and 2,500 shots that hurt the ones near them",
}
KINDS = {"noira": "Noira", "plain": "Rust", "tuned": "Rust, tuned"}


def run(args, **options):
    done = subprocess.run(args, capture_output=True, text=True, encoding="utf-8", **options)
    if done.returncode != 0:
        sys.exit(f"{' '.join(map(str, args))} failed:\n{done.stdout[-2000:]}{done.stderr[-2000:]}")
    return done.stdout


def build():
    """Builds every version and gives the path of each executable."""
    noir = os.path.join(ROOT, "target", "release", "noir" + EXE)
    if not os.path.isfile(noir):
        sys.exit("Build the engine first: cargo build --release")
    manifest = os.path.join(BENCH, "rust", "Cargo.toml")
    env = dict(os.environ, CARGO_TARGET_DIR=TARGET)
    run(["cargo", "build", "--release", "--manifest-path", manifest], env=env)
    exes = {}
    for game in GAMES:
        with open(os.path.join(BENCH, game, "main.scene")) as a, open(os.path.join(BENCH, "rust", game + ".scene")) as b:
            if a.read() != b.read():
                sys.exit(f"bench/noira/rust/{game}.scene isn't the same as {game}/main.scene.")
        out = os.path.join(TARGET, "export", game)
        run([noir, "export", os.path.join(BENCH, game), "--out", out])
        exes[game, "noira"] = os.path.join(out, game + EXE)
        for kind in ("plain", "tuned"):
            exes[game, kind] = os.path.join(TARGET, "release", f"{game}_{kind}{EXE}")
    return exes


def play(exe, frames, window):
    """One run: the state it ended in, and its times in milliseconds a frame."""
    result = os.path.join(TARGET, "result.json")
    args = [exe, "run", "--frames", str(frames), "--checkpoint-every", str(frames), "--result", result]
    env = dict(os.environ)
    if window:
        env["NOIR_BENCH_STATS"] = "steps"
    else:
        args += ["--headless", "--profile"]
    out = run(args, env=env, cwd=os.path.dirname(exe))
    with open(result, encoding="utf-8") as f:
        report = json.load(f)
    if window:
        lines = [json.loads(line) for line in out.splitlines() if line.startswith("{")]
        stats = next(line for line in lines if line["event"] == "frame_stats")
        step, prepare, draw, submit = stats["split_ms"]
        times = {"step": step, "prepare": prepare, "draw": draw, "submit": submit, "frame": stats["p50_ms"]}
    else:
        # Noira's rules are three systems, one for each event.
        rules = [s for s in report["profile"]["systems"] if s["name"].startswith("rules")]
        times = {"rules": sum(s["avg_ms"] for s in rules)}
    return report["final_hash"], times


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--window", action="store_true", help="time whole frames in a window too")
    p.add_argument("--frames", type=int, default=600)
    p.add_argument("--rounds", type=int, default=7)
    p.add_argument("--json", metavar="FILE", help="save every number")
    a = p.parse_args()
    exes = build()
    raw, hashes = {}, {}
    for _ in range(a.rounds):
        for (game, kind), exe in exes.items():
            for window in [False, True] if a.window else [False]:
                state, times = play(exe, a.frames, window)
                hashes.setdefault(game, state)
                if state != hashes[game]:
                    sys.exit(f"{game}: {KINDS[kind]} ended in state {state}, another version in {hashes[game]}.")
                for name, ms in times.items():
                    raw.setdefault((game, kind, name), []).append(ms)
    names = ["rules"] + (["step", "prepare", "draw", "submit", "frame"] if a.window else [])
    print(f"{platform.system()} {platform.machine()}, {a.rounds} rounds of {a.frames} frames, ms a frame, median round")
    for game, about in GAMES.items():
        print(f"\n{game}: {about}. All end in state {hashes[game]}.")
        print(f"  {'':12}" + "".join(f"{n:>10}" for n in names) + "   rules, fastest to slowest")
        for kind, title in KINDS.items():
            rules = raw[game, kind, "rules"]
            row = "".join(f"{statistics.median(raw[game, kind, n]):10.3f}" for n in names)
            print(f"  {title:12}{row}   {min(rules):.3f} to {max(rules):.3f}")
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            rows = [{"game": g, "version": k, "time": n, "ms": v} for (g, k, n), v in raw.items()]
            json.dump({"frames": a.frames, "states": hashes, "times": rows}, f, indent=1)


if __name__ == "__main__":
    main()
