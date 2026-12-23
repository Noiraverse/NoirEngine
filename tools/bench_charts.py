"""Turns docs/bench/results.json into one SVG bar chart per metric in
docs/bench/charts/. Run: python tools/bench_charts.py

Bars are sorted best first. The winning row (every one, on a tie) sits on a
soft warm-grey band with a "\u2605 best" tag, unless the metric has
"best": false because its rows weren't measured alike. NoirEngine is orange with a bold
label; every other engine keeps one muted color in every chart. A metric whose
values span more than 10x uses a log axis, and says so. Backgrounds are
transparent and text is mid-gray, so the charts read on GitHub's light
and dark themes alike."""
import json
import math
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DATA = os.path.join(ROOT, "docs", "bench", "results.json")
OUT = os.path.join(ROOT, "docs", "bench", "charts")

ACCENT = "#f2711c"
MUTED = ["#9aa0a6", "#a3907c", "#8fa3a0", "#b08c8c", "#9c9a7a", "#7f8fa6", "#a39ab0", "#8c9c88", "#b0a08c"]
TEXT = "#8b949e"
BADGE_HIGHER = "#7d6e52"  # muted sand
BADGE_LOWER = "#566270"  # muted slate
GOLD = "#8f7434"  # muted gold for the best result: AA-ish on light and dark
GRID = "#8b949e"


def fmt(v):
    if v >= 1000 and v == int(v):
        return f"{int(v):,}"
    if v >= 100:
        return f"{v:,.0f}"
    if v >= 10:
        return f"{v:.1f}".rstrip("0").rstrip(".")
    return f"{v:.2f}".rstrip("0").rstrip(".")


def esc(s):
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def chart(metric, engines, colors):
    vals = [(k, v) for k, v in metric["values"].items() if isinstance(v, (int, float))]
    missing = [k for k, v in metric["values"].items() if not isinstance(v, (int, float))]
    lower = metric["better"] == "lower"
    vals.sort(key=lambda kv: kv[1], reverse=not lower)
    lo, hi = min(v for _, v in vals), max(v for _, v in vals)
    log = lo > 0 and hi / lo > 10
    left, width, bar, gap, top = 170, 420, 22, 8, 58
    rows = len(vals) + len(missing)
    height = top + rows * (bar + gap) + 34

    def x(v):
        if log:
            a, b = math.log10(lo) - 0.3, math.log10(hi)
            return left + max(4, (math.log10(v) - a) / (b - a) * width)
        return left + max(2, v / hi * width)

    unit = metric["unit"]
    sub = unit + (", log scale" if log else "")
    badge = "\u2193 Lower is better" if lower else "\u2191 Higher is better"
    s = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{left + width + 110}" height="{height}" '
        f'viewBox="0 0 {left + width + 110} {height}" font-family="Segoe UI, Helvetica, Arial, sans-serif">',
        f'<title>{esc(metric["title"])} ({esc(sub)}; {badge})</title>',
        f'<text x="10" y="22" font-size="16" font-weight="600" fill="{TEXT}">{esc(metric["title"])}</text>',
        f'<text x="10" y="42" font-size="12" fill="{TEXT}">{esc(sub)}</text>',
        # The badge: white text on sand (higher) or slate (lower), soft tones with AA contrast,
        # so the direction shows at a glance without bright colours.
        f'<rect x="{left + width + 110 - 196}" y="8" width="186" height="28" rx="14" fill="{BADGE_LOWER if lower else BADGE_HIGHER}"/>',
        f'<text x="{left + width + 110 - 103}" y="27" font-size="15" font-weight="700" text-anchor="middle" fill="#ffffff">{badge}</text>',
    ]
    y = top
    for k, v in vals:
        name = engines[k]["name"]
        weight = "700" if k == "noir" else "400"
        s.append(f'<text x="{left - 8}" y="{y + bar * 0.7}" font-size="13" text-anchor="end" font-weight="{weight}" fill="{TEXT}">{esc(name)}</text>')
        best = metric.get("best", True) and v == vals[0][1]  # ties all win
        if best:
            # A muted gold band and outline behind every winning row.
            s.append(f'<rect x="4" y="{y - gap / 2}" width="{left + width + 102}" height="{bar + gap}" rx="4" fill="{GOLD}" fill-opacity="0.2" stroke="{GOLD}" stroke-opacity="0.8" stroke-width="1.5"/>')
        fill = colors[k]
        outline = f' stroke="{ACCENT}" stroke-width="3"' if k == "noir" else ""
        s.append(f'<rect x="{left}" y="{y}" width="{x(v) - left:.1f}" height="{bar}" rx="3" fill="{fill}"{outline}/>')
        label = fmt(v) + ("  \u2605 best" if best else "")
        s.append(f'<text x="{x(v) + 6:.1f}" y="{y + bar * 0.7}" font-size="12" font-weight="{"700" if best or k == "noir" else "400"}" fill="{GOLD if best else TEXT}">{esc(label)}</text>')
        y += bar + gap
    for k in missing:
        s.append(f'<text x="{left - 8}" y="{y + bar * 0.7}" font-size="13" text-anchor="end" fill="{TEXT}">{esc(engines[k]["name"])}</text>')
        why = metric["values"][k] or "n/a"
        s.append(f'<text x="{left + 6}" y="{y + bar * 0.7}" font-size="12" font-style="italic" fill="{TEXT}">{esc(str(why))}</text>')
        y += bar + gap
    s.append(f'<line x1="{left}" y1="{top - 4}" x2="{left}" y2="{y - gap + 4}" stroke="{GRID}" stroke-opacity="0.5"/>')
    s.append("</svg>")
    return "\n".join(s) + "\n"


def main():
    data = json.load(open(DATA, encoding="utf-8"))
    engines = data["engines"]
    colors, i = {}, 0
    for k in engines:
        if k == "noir":
            colors[k] = ACCENT
        else:
            colors[k] = MUTED[i % len(MUTED)]
            i += 1
    os.makedirs(OUT, exist_ok=True)
    made = []
    for m in data["metrics"]:
        if not any(isinstance(v, (int, float)) for v in m["values"].values()):
            continue
        path = os.path.join(OUT, f'{m["id"]}.svg')
        open(path, "w", encoding="utf-8", newline="\n").write(chart(m, engines, colors))
        made.append(m["id"])
    print(f"{len(made)} charts in {os.path.relpath(OUT, ROOT)}: {', '.join(made)}")


if __name__ == "__main__":
    sys.exit(main())
