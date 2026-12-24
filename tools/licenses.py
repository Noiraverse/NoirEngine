"""Writes the licenses of the crates that NoirEngine is built from, and of Noira.

Run it after a change in Cargo.lock: python3 tools/licenses.py

It makes the list of every crate in THIRD-PARTY-NOTICES.md, and
THIRD-PARTY-LICENSES.txt with the text of each license, which `noir licenses`
prints and `noir export` puts beside a game.
"""

import json
import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILDS = [
    ("noir_cli", "x86_64-unknown-linux-gnu"),
    ("noir_cli", "x86_64-pc-windows-msvc"),
    ("noir_player", "wasm32-unknown-unknown"),
    ("noir_player", "aarch64-linux-android"),
]
FILE = re.compile(r"licen|copying|notice|copyright|unlicen", re.I)


def cargo(*args):
    out = subprocess.run(["cargo", *args, "--locked"], cwd=ROOT, check=True, capture_output=True)
    return out.stdout.decode("utf-8")


def texts_of(folder):
    """The license texts in a crate's folder, without the part of Apache-2.0 that isn't a term."""
    for top in sorted(os.listdir(folder)):
        if not FILE.match(top):
            continue
        at = folder / top
        for file in [at] if at.is_file() else sorted(p for p in at.rglob("*") if p.is_file()):
            text = file.read_text("utf-8", errors="replace").replace("\r\n", "\n").strip("\n")
            end = "END OF TERMS AND CONDITIONS"
            if text.lstrip().startswith("Apache License") and end in text:
                text = text[: text.index(end) + len(end)]
            yield text


def main():
    packages = json.loads(cargo("metadata", "--format-version", "1"))["packages"]
    packages = {(p["name"], p["version"]): p for p in packages if p["source"]}

    notices = ROOT / "THIRD-PARTY-NOTICES.md"
    head = "| Crate | Version | License |\n|---|---|---|\n"
    text = notices.read_text("utf-8")
    text = text[: text.index(head) + len(head)]
    for (name, version), p in sorted(packages.items()):
        text += f"| {name} | {version} | {p['license']} |\n"
    notices.write_text(text, "utf-8", newline="\n")

    used = set()
    for package, target in BUILDS:
        tree = cargo("tree", "-p", package, "-e", "normal", "--prefix", "none", "-f", "{p}", "--target", target)
        for line in tree.splitlines():
            words = line.split()
            if len(words) > 1 and (words[0], words[1][1:]) in packages:
                used.add((words[0], words[1][1:]))

    # The compiled rules of NoirEngine and of each game have Noira's runtime in them.
    # Noira has the same license as NoirEngine.
    noira = (ROOT / "crates/noir_rules/noira.txt").read_text("utf-8").split()[1]
    found, without = {}, []
    for text in texts_of(ROOT):
        notice = text.startswith("NoirEngine")
        found[" ".join(text.split())] = (text, [("NoirEngine", "")] + [("Noira", noira)] * (not notice))
    for key in sorted(used):
        p = packages[key]
        texts = list(texts_of(Path(p["manifest_path"]).parent))
        if not texts:
            without.append(f"{key[0]} {key[1]} ({p['license']}), {p['repository']}")
        for text in texts:
            crates = found.setdefault(" ".join(text.split()), (text, []))[1]
            if key not in crates:
                crates.append(key)

    out = "NoirEngine and the games made with it contain the Rust crates below and the runtime of\n"
    out += "Noira, https://github.com/Noiraverse/Noira. Each license stands under the names of what\n"
    out += "it belongs to.\n"
    line = "=" * 80
    for text, crates in found.values():
        out += f"\n{line}\n" + "\n".join(f"{n} {v}".strip() for n, v in crates) + f"\n{line}\n\n{text}\n"
    out += f"\n{line}\nThese crates come without a text of their own. Each can be used under the Apache\n"
    out += "License, Version 2.0, which is above.\n" + line + "\n\n" + "\n".join(without) + "\n"
    (ROOT / "THIRD-PARTY-LICENSES.txt").write_text(out, "utf-8", newline="\n")
    bad = [w for w in without if "Apache-2.0" not in w]
    if bad:
        raise SystemExit("no license text for: " + "; ".join(bad))


main()
