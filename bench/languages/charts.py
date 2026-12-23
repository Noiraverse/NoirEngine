"""Draws the results of run.py as bar charts in charts/, in the style of NoirEngine's, and prints a table with the best marked.

python bench/languages/charts.py bench/languages/results/NAME.json

Noira is orange, and every other language has the same color in all charts. The best is on top with a gold band.
When the slowest takes more than ten times as long as the fastest, the axis is logarithmic and the chart says so.
The background is transparent and the text gray, so the charts can be read on light and dark pages.
"""

import json
import math
import sys
from html import escape
from pathlib import Path

OUT = Path(__file__).parent / "charts"
RULES = {
    "game": "Whole game",
    "chase": "10,000 enemies walk to the player",
    "follow": "10,000 enemies walk to each other",
    "hits": "1,000 shots look for enemies",
    "spray": "100 new shots a frame",
}
STYLES = {"tuned": "tuned by hand", "plain": "plain code"}
SHORT = {"C++ (Clang, only for this processor)": "C++ (Clang, AVX2)"}
IN_TABLE = ["Noira", "C (Clang)", "C++ (Clang, only for this processor)", "Rust", "Zig", "Odin", "C#", "TypeScript (Node)", "GDScript (Godot)"]

# This has one version, which its compiler tunes, so it is in the charts of both styles.
ONE_VERSION = ["Noira"]
NOIRA = "#f2711c"
MUTED = ["#9aa0a6", "#a3907c", "#8fa3a0", "#b08c8c", "#9c9a7a", "#7f8fa6", "#a39ab0", "#8c9c88", "#b0a08c"]
TEXT, GOLD, BADGE = "#8b949e", "#8f7434", "#566270"
LEFT, WIDTH, RIGHT, BAR, GAP, TOP = 170, 420, 110, 22, 8, 58


def digits(time):
    return f"{time:.0f}" if time >= 100 else f"{time:.2g}" if time < 0.1 else f"{time:.3g}"


def times(languages, rule, style):
    """Fastest first."""
    found = [(name, r["ms"][rule].get(style, r["ms"][rule].get("plain") if name in ONE_VERSION else None)) for name, r in languages.items()]
    return sorted(((name, ms) for name, ms in found if ms), key=lambda row: row[1])


def chart(title, unit, rows, colors):
    least, most = rows[0][1], rows[-1][1]
    log = most / least > 10
    start = math.log10(least) - 0.3
    long = lambda ms: WIDTH * ((math.log10(ms) - start) / (math.log10(most) - start) if log else ms / most)
    unit += ", log scale" if log else ""
    wide, high = LEFT + WIDTH + RIGHT, TOP + len(rows) * (BAR + GAP) + 10
    text = lambda x, y, size, words, more="", fill=TEXT: f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" fill="{fill}"{more}>{escape(words)}</text>'
    bold, right = ' font-weight="700"', ' text-anchor="end"'
    svg = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{wide}" height="{high}" viewBox="0 0 {wide} {high}" font-family="Segoe UI, Helvetica, Arial, sans-serif">',
        f"<title>{escape(title)} ({escape(unit)}; lower is better)</title>",
        text(10, 22, 16, title, ' font-weight="600"'),
        text(10, 42, 12, unit),
        f'<rect x="{wide - 196}" y="8" width="186" height="28" rx="14" fill="{BADGE}"/>',
        text(wide - 103, 27, 15, "↓ Lower is better", bold + ' text-anchor="middle"', "#ffffff"),
    ]
    for at, (name, ms) in enumerate(rows):
        y, noira, best = TOP + at * (BAR + GAP), name in ONE_VERSION, digits(ms) == digits(least)
        if best:
            svg.append(f'<rect x="4" y="{y - GAP / 2}" width="{wide - 8}" height="{BAR + GAP}" rx="4" fill="{GOLD}" fill-opacity="0.2" stroke="{GOLD}" stroke-opacity="0.8" stroke-width="1.5"/>')
        svg += [
            text(LEFT - 8, y + BAR * 0.7, 13, SHORT.get(name, name), right + bold * noira),
            f'<rect x="{LEFT}" y="{y}" width="{max(long(ms), 2):.1f}" height="{BAR}" rx="3" fill="{colors[name]}"/>',
            text(LEFT + long(ms) + 6, y + BAR * 0.7, 12, digits(ms) + "  ★ best" * best, bold * (best or noira), GOLD if best else TEXT),
        ]
    svg.append(f'<line x1="{LEFT}" y1="{TOP - 4}" x2="{LEFT}" y2="{high - 10}" stroke="{TEXT}" stroke-opacity="0.5"/>')
    return "\n".join([*svg, "</svg>"]) + "\n"


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    data = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    languages = data["languages"]
    others = [name for name in languages if name not in ONE_VERSION]
    colors = dict.fromkeys(ONE_VERSION, NOIRA) | {name: MUTED[at % len(MUTED)] for at, name in enumerate(others)}
    processor = data["processor"].replace("(R)", "").replace("(TM)", "")
    OUT.mkdir(exist_ok=True)
    print(f"| ms per frame, ↓ lower is better | {' | '.join(SHORT.get(name, name) for name in IN_TABLE)} |\n|---|{'---:|' * len(IN_TABLE)}")
    for rule, title in RULES.items():
        for style, how in STYLES.items():
            rows = times(languages, rule, style)
            unit = f"ms per frame on {processor}, Noira {languages['Noira']['version']}"
            (OUT / f"{rule}_{style}.svg").write_text(chart(f"{title}, {how}", unit, rows, colors), encoding="utf-8", newline="\n")
            ms = dict(rows)
            shown = {name: digits(ms[name]) for name in IN_TABLE if name in ms}
            best = digits(min(ms[name] for name in shown))
            cells = [f"**{shown[name]} ★**" if shown.get(name) == best else shown.get(name, "") for name in IN_TABLE]
            print(f"| {title}, {how} | {' | '.join(cells)} |")


main()
