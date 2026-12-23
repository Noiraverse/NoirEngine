"""Builds four rules and a whole game in every language it finds a compiler for, times them, and checks that all give the same answer.

    python bench/languages/run.py                 everything, five rounds
    python bench/languages/run.py --rounds 1      faster and rougher
    python bench/languages/run.py --only noira,rust

Prints the tables, and a full run also saves them in results/, named after the processor and the version of Noira. A language without a compiler is left out and named.
Exits with 1 when a language fails to build or gives another answer.
"""

import argparse
import datetime
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
from pathlib import Path
from time import monotonic

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
OUT = ROOT / "target/languages"
FRAMEWORK = ROOT / "crates/noir_rules"
# The tests play these too.
GAMES = FRAMEWORK / "tests/noirengine/benchmarks/rules"
EXE = ".exe" if os.name == "nt" else ""
RULES = ["chase", "follow", "hits", "spray"]
GAME = "game"
# The game is long to write, so only these have it.
WITH_GAME = ["noira", "rust", "clang", "native", "msvc", "c", "zig", "odin"]
STYLES = ["plain", "tuned"]
# What Noira's bench adds up: the numbers of components, and the columns that count for each.
MOVING = ["c0_x", "c0_y", "c1_x", "c1_y"]
NOIRA = {
    "chase": {8: MOVING},
    "follow": {8: MOVING},
    "hits": {8: ["c0_x", "c0_y", "c8_hp"]},
    "spray": {9: MOVING},
    "game": {8: [*MOVING, "c8_hp"], 9: MOVING, 10: MOVING, 11: ["c11_score", "c11_hurt"]},
}


def run(*command, **options):
    done = subprocess.run([str(c) for c in command], capture_output=True, text=True, encoding="utf-8", errors="replace", **options)
    if done.returncode:
        raise RuntimeError(f"{' '.join(map(str, command))}\n{(done.stdout + done.stderr)[-3000:]}")
    return done.stdout + done.stderr


def first_line(*command):
    return run(*command).strip().splitlines()[0]


def clang_version(name):
    # Ubuntu puts its own name in front.
    return re.search(r"version (\S+)", first_line(tool(name), "--version"))[1]


def result(*command):
    """What a program measured, `TIME HASH SUM`. Zig writes it to stderr, and Godot can have warnings after it."""
    text = run(*command)
    for line in reversed(text.splitlines()):
        if re.match(r"\d+(\.\d+)?( |$)", line):
            return line.split()
    raise RuntimeError(f"{' '.join(map(str, command))}\nprinted no time:\n{text[-3000:]}")


def tool(name):
    path = shutil.which(name)
    if not path:
        raise FileNotFoundError(name)
    return path


# Each of these builds one language and gives its version and a function from rule and style to a command.


def noira():
    """Needs Noira where `noir` keeps it. NOIRA_COMPILER can be the path of another one."""
    if os.name != "nt":
        raise FileNotFoundError("Windows, whose clock bench.na asks for")
    listed = (FRAMEWORK / "noira.txt").read_text(encoding="utf-8")
    version, digest = re.search(r"noira (\S+)\s+windows (\S+)", listed).groups()
    compiler = os.environ.get("NOIRA_COMPILER") or Path(os.environ["LOCALAPPDATA"]) / f"noi/noira-{version}-{digest}.exe"
    if not Path(compiler).exists():
        raise FileNotFoundError(f"Noira {version}, which `noir` downloads when it runs a game")
    # A copy of `noirengine` whose games time their frames. What it makes of the rules stays the same.
    copy = OUT / "noira"
    shutil.rmtree(copy, ignore_errors=True)
    copy.mkdir()
    run(compiler, "shared", copy / "files")
    shutil.copytree(FRAMEWORK / "rules", copy / "files", dirs_exist_ok=True)
    live = copy / "files/game_live.na"
    text = live.read_text(encoding="utf-8")
    if text.count("fn run_game(") != 1:
        raise RuntimeError("game_live.na no longer has one `fn run_game(`, so run.py has to change too")
    text = text.replace("fn run_game(", "fn usual_run_game(") + (HERE / "noira/bench.na").read_text(encoding="utf-8")
    live.write_text(text, encoding="utf-8", newline="\n")
    timing = copy / "timing.exe"
    run(compiler, "build", copy / "files/main.na", "--out", timing)
    programs = {}
    for rule, parts in NOIRA.items():
        game = copy / f"{rule}.exe"
        run(timing, "build", GAMES / rule / "main.na", "--out", game, env={**os.environ, "NOIRA": str(compiler)})
        programs[rule] = [game, 120 if rule == "hits" else 600, *(word for part, columns in parts.items() for word in (part, *columns))]
    version = first_line(compiler, "version").split()[-1]
    return version, lambda rule, style: programs[rule] if style == "plain" else None


def rust():
    rustc = tool("rustc")
    # No -Clto and -Ccodegen-units=1, because those make the tuned spray twice as slow here.
    flags = ["-Copt-level=3", "-Cpanic=abort"]
    run(rustc, *flags, "--edition", "2024", HERE / "rust/bench.rs", "-o", OUT / f"rust{EXE}")
    return first_line(rustc, "-V").split()[1], lambda rule, style: [OUT / f"rust{EXE}", rule, style]


CLANG = ["-O3", "-std=c++20", "-fno-math-errno", "-ffp-contract=off"]


def clang():
    # -fno-math-errno lets sqrt be one instruction. No fused multiply-add, which would change the last digit.
    run(tool("clang++"), *CLANG, HERE / "cpp/bench.cpp", "-o", OUT / f"clang{EXE}")
    return clang_version("clang++"), lambda rule, style: [OUT / f"clang{EXE}", rule, style]


def native():
    run(tool("clang++"), *CLANG, "-march=native", HERE / "cpp/bench.cpp", "-o", OUT / f"native{EXE}")
    return "", lambda rule, style: [OUT / f"native{EXE}", rule, style]


def c():
    flags = ["-O3", "-std=gnu17", "-fno-math-errno", "-ffp-contract=off"]
    run(tool("clang"), *flags, HERE / "c/bench.c", "-o", OUT / f"c{EXE}")
    return clang_version("clang"), lambda rule, style: [OUT / f"c{EXE}", rule, style]


def d():
    flags = ["-O3", "-release", "-boundscheck=off", "-mcpu=x86-64", f"-of={OUT / f'd{EXE}'}", f"-od={OUT / 'd-parts'}"]
    run(tool("ldc2"), *flags, HERE / "d/bench.d")
    return re.search(r"\(([\d.]+)\)", first_line(tool("ldc2"), "--version"))[1], lambda rule, style: [OUT / f"d{EXE}", rule, style]


def nim():
    # `danger` leaves out the checks, as in Zig's ReleaseFast.
    flags = ["-d:danger", "--cc:clang", "--passC:-O3 -fno-math-errno -ffp-contract=off", "--hints:off"]
    run(tool("nim"), "c", *flags, f"--nimcache:{OUT / 'nim-parts'}", f"-o:{OUT / f'nim{EXE}'}", HERE / "nim/bench.nim")
    return first_line(tool("nim"), "--version").split()[3], lambda rule, style: [OUT / f"nim{EXE}", rule, style]


def msvc():
    root = Path(os.environ.get("ProgramFiles(x86)", "")) / "Microsoft Visual Studio"
    found = sorted(root.glob("*/*/VC/Auxiliary/Build/vcvars64.bat"))
    if not found:
        raise FileNotFoundError("cl (Visual Studio Build Tools)")
    # A file, because cmd reads the quotes of a command line in its own way.
    script = OUT / "msvc.bat"
    script.write_text(f'@call "{found[-1]}" >nul 2>nul\n@cl /nologo /O2 /std:c++20 /EHsc "{HERE / "cpp/bench.cpp"}" /Fe:msvc.exe /Fo:msvc.obj\n')
    run("cmd", "/c", script, cwd=OUT)
    version = found[-1].parents[2] / "Tools/MSVC"
    return sorted(version.iterdir())[-1].name, lambda rule, style: [OUT / "msvc.exe", rule, style]


def zig():
    flags = ["-OReleaseFast", "-mcpu=baseline", f"-femit-bin={OUT / f'zig{EXE}'}", "--cache-dir", OUT / "zig-cache"]
    run(tool("zig"), "build-exe", *flags, HERE / "zig/bench.zig")
    return first_line(tool("zig"), "version"), lambda rule, style: [OUT / f"zig{EXE}", rule, style]


def odin():
    # Without bounds checks, as in Zig's ReleaseFast.
    flags = ["-o:speed", "-no-bounds-check", "-microarch:generic", f"-out:{OUT / f'odin{EXE}'}"]
    run(tool("odin"), "build", HERE / "odin", *flags)
    return first_line(tool("odin"), "version").split()[-1], lambda rule, style: [OUT / f"odin{EXE}", rule, style]


def go():
    if os.name != "nt":
        raise FileNotFoundError("Windows, whose clock bench.go asks for")
    run(tool("go"), "build", "-o", OUT / "go.exe", HERE / "go/bench.go")
    return first_line(tool("go"), "version").split()[2].removeprefix("go"), lambda rule, style: [OUT / "go.exe", rule, style]


def csharp():
    dotnet = tool("dotnet")
    run(dotnet, "build", HERE / "csharp", "-c", "Release", "-v", "q", "--artifacts-path", OUT / "csharp-parts", "-o", OUT / "csharp")
    return ".NET " + first_line(dotnet, "--version"), lambda rule, style: [OUT / f"csharp/bench{EXE}", rule, style]


def node():
    return first_line(tool("node"), "-v").removeprefix("v"), lambda rule, style: [tool("node"), HERE / "typescript/bench.ts", rule, style]


def bun():
    return first_line(tool("bun"), "-v"), lambda rule, style: [tool("bun"), HERE / "typescript/bench.ts", rule, style]


def luajit():
    return first_line(tool("luajit"), "-v").split()[1], lambda rule, style: [tool("luajit"), HERE / "lua/bench.lua", rule, style]


def luau():
    # Its command line has no option that prints a version.
    command = [tool("luau"), "-O2", "--codegen", HERE / "lua/bench.lua", "-a"]
    return "", lambda rule, style: [*command, rule, style]


def godot():
    steam = Path(os.environ.get("ProgramFiles(x86)", "")) / "Steam/steamapps/common/Godot Engine/godot.windows.opt.tools.64.exe"
    path = os.environ.get("GODOT") or (steam if steam.exists() else tool("godot"))
    command = [path, "--headless", "--script", HERE / "gdscript/bench.gd", "--"]
    return first_line(path, "--version").split(".stable")[0], lambda rule, style: [*command, rule, style]


LANGUAGES = {
    "noira": ("Noira", noira),
    "rust": ("Rust", rust),
    "clang": ("C++ (Clang)", clang),
    "native": ("C++ (Clang, only for this processor)", native),
    "msvc": ("C++ (Microsoft)", msvc),
    "c": ("C (Clang)", c),
    "zig": ("Zig", zig),
    "odin": ("Odin", odin),
    "d": ("D", d),
    "nim": ("Nim", nim),
    "go": ("Go", go),
    "csharp": ("C#", csharp),
    "node": ("TypeScript (Node)", node),
    "bun": ("TypeScript (Bun)", bun),
    "luajit": ("Lua (LuaJIT)", luajit),
    "luau": ("Luau", luau),
    "godot": ("GDScript (Godot)", godot),
}


def processor():
    if os.name == "nt":
        import winreg

        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as key:
            return winreg.QueryValueEx(key, "ProcessorNameString")[0].strip()
    # Linux only gives the architecture otherwise, such as x86_64.
    info = Path("/proc/cpuinfo")
    model = re.search(r"model name\s*:\s*(.+)", info.read_text()) if info.exists() else None
    return model[1].strip() if model else platform.processor() or platform.machine()


def short_name(processor):
    """`AMD Ryzen 7 5700X3D 8-Core Processor` becomes `ryzen-7-5700x3d`."""
    name = re.sub(r"\(R\)|\(TM\)|Intel|AMD|\bCore\b(?!-)|\bCPU\b|@.*|\S+-Core Processor|\S+ Gen\b", " ", processor)
    return "-".join(re.findall(r"[a-z0-9]+", name.lower())) or "unknown"


def use_fast_cores():
    """Keeps the programs off the slow cores that some processors also have, where they would take twice as long."""
    if os.name != "nt":
        return
    import ctypes

    kernel, size = ctypes.windll.kernel32, ctypes.c_ulong()
    kernel.GetCurrentProcess.restype = ctypes.c_void_p
    kernel.GetSystemCpuSetInformation(None, 0, ctypes.byref(size), None, 0)
    data = ctypes.create_string_buffer(size.value)
    kernel.GetSystemCpuSetInformation(data, size, ctypes.byref(size), None, 0)
    # One record of 32 bytes for each logical processor: byte 14 is its number and byte 18 how fast it is.
    cores = [(data.raw[at + 14], data.raw[at + 18]) for at in range(0, size.value, 32)]
    fastest = max(speed for _, speed in cores)
    mask = sum(1 << number for number, speed in cores if speed == fastest)
    HIGH_PRIORITY = 0x80
    process = ctypes.c_void_p(kernel.GetCurrentProcess())
    if not kernel.SetProcessAffinityMask(process, ctypes.c_size_t(mask)) or not kernel.SetPriorityClass(process, HIGH_PRIORITY):
        sys.exit("can't choose the cores to run on")


def digits(time):
    return f"{time:.0f}" if time >= 100 else f"{time:.2g}" if time < 0.1 else f"{time:.3g}"


def game_table(results):
    lines = ["| Language | Plain | Tuned |", "|---|---:|---:|"]
    rows = [(name, r["ms"][GAME]) for name, r in results.items() if r["ms"][GAME]]
    rows.sort(key=lambda row: min(row[1].values()))
    for name, ms in rows:
        lines.append(f"| {name} | {digits(ms['plain'])} | {digits(ms['tuned']) if 'tuned' in ms else ''} |")
    return "\n".join(lines)


def table(results, style):
    lines = [f"| Language | {' | '.join(RULES)} |", f"|---|{'---:|' * len(RULES)}"]
    # Noira has one way to write a rule, so its times stand in the tables of both styles.
    rows = [(name, r["ms"]) for name, r in results.items() if style in r["ms"]["chase"] or name == "Noira"]
    time = lambda ms, rule: ms[rule].get(style, ms[rule].get("plain"))
    best = {rule: min(time(ms, rule) for _, ms in rows) for rule in RULES}
    rows.sort(key=lambda row: statistics.geometric_mean(time(row[1], rule) / best[rule] for rule in RULES))
    for name, ms in rows:
        lines.append(f"| {name} | {' | '.join(digits(time(ms, rule)) for rule in RULES)} |")
    return "\n".join(lines)


def main():
    # Windows runs a program's output through its old code page otherwise.
    sys.stdout.reconfigure(encoding="utf-8")
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--rounds", type=int, default=5)
    options.add_argument("--only", default=",".join(LANGUAGES), help="names from: " + ", ".join(LANGUAGES))
    options.add_argument("--lines", action="store_true", help="print a line for each time instead of tables")
    options = options.parse_args()
    chosen = options.only.split(",")
    unknown = set(chosen) - set(LANGUAGES)
    if unknown:
        sys.exit(f"unknown: {', '.join(unknown)}. Choose from {', '.join(LANGUAGES)}.")
    OUT.mkdir(parents=True, exist_ok=True)
    results, commands, players, left_out, wrong = {}, {}, set(), [], []
    for key in chosen:
        name, build = LANGUAGES[key]
        print(f"building {name}", file=sys.stderr)
        try:
            version, command = build()
        except FileNotFoundError as e:
            left_out.append(f"{name} (needs {e.args[0]})")
            continue
        except RuntimeError as e:
            wrong.append(f"{name} doesn't build: {e}")
            continue
        results[name] = {"version": version, "ms": {rule: {} for rule in NOIRA}, "runs": {rule: {} for rule in NOIRA}}
        commands[name] = command
        if key in WITH_GAME:
            players.add(name)
    if not commands:
        sys.exit("\n".join([f"Left out: {name}." for name in left_out] + wrong))
    use_fast_cores()
    # Round by round instead of language by language, so that a busy minute doesn't land on one of them.
    times, answers, slow = {}, {}, set()
    for number in range(options.rounds):
        for rule in NOIRA:
            for style in STYLES:
                for name, command in commands.copy().items():
                    line = command(rule, style)
                    if not line or rule == GAME and name not in players or (name, rule, style) in slow:
                        continue
                    print(f"round {number + 1}: {rule}, {style}, {name}", file=sys.stderr)
                    began = monotonic()
                    try:
                        time, *answer = result(*line)
                    except RuntimeError as e:
                        # The other languages still count.
                        wrong.append(f"{name} doesn't run: {e}")
                        del commands[name], results[name]
                        times = {key: list for key, list in times.items() if key[0] != name}
                        answers = {key: answer for key, answer in answers.items() if key[0] != name}
                        continue
                    # One try has to do for the slowest, or five rounds would take hours.
                    if monotonic() - began > 20:
                        slow.add((name, rule, style))
                    times.setdefault((name, rule, style), []).append(float(time))
                    answers[name, rule, style] = answer
    for (name, rule, style), list in times.items():
        results[name]["ms"][rule][style] = statistics.median(list)
        results[name]["runs"][rule][style] = list
    for rule in NOIRA:
        found = {key: answer for key, answer in answers.items() if key[1] == rule and len(answer) > 1}
        hashes = [answer[0] for answer in found.values() if answer[0] != "-"]
        right = statistics.mode(hashes) if hashes else None
        total = statistics.median(float(answer[1]) for answer in found.values()) if found else 0
        for (name, _, style), (hash, sum, *_) in found.items():
            # The 64-bit ones round differently, so only their sums can be compared.
            if hash not in ("-", right) or abs(float(sum) - total) > 1e-6 * abs(total):
                wrong.append(f"{name}, {rule}, {style}: another answer, {hash} {sum} instead of {right} {total}")
    where = {"processor": processor(), "system": platform.platform(), "date": str(datetime.date.today()), "rounds": options.rounds}
    if options.lines:
        for (name, rule, style) in times:
            print(name, rule, style, results[name]["ms"][rule][style])
        sys.exit("\n".join(wrong) or 0)
    parts = [
        f"{where['processor']}, {where['system']}, {where['date']}, rounds: {options.rounds}. Milliseconds per frame, lower is better.",
        "Versions: " + ", ".join(f"{name} {r['version']}".strip() for name, r in results.items()) + ".",
    ]
    if players:
        parts += ["## Whole game", game_table(results)]
    for style in STYLES:
        parts += [f"## {style.capitalize()}", table(results, style)]
    if left_out:
        parts.append(f"Left out: {', '.join(left_out)}.")
    parts.append("WRONG:\n" + "\n".join(wrong) if wrong else "All versions of a rule gave the same answer.")
    text = "\n\n".join(parts) + "\n"
    print(text)
    if options.only == ",".join(LANGUAGES) and "Noira" in results:
        file = HERE / "results" / f"{short_name(where['processor'])}-noira-{results['Noira']['version']}"
        file.parent.mkdir(exist_ok=True)
        Path(f"{file}.md").write_text(f"# Results on {where['processor']}\n\n{text}", encoding="utf-8", newline="\n")
        Path(f"{file}.json").write_text(json.dumps({**where, "left_out": left_out, "languages": results}, indent=1) + "\n", encoding="utf-8", newline="\n")
    sys.exit(bool(wrong))


main()
