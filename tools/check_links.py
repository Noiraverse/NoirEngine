"""Fails if a relative link or image in README.md or docs/ points to a file git doesn't track.

The check uses git's exact letter case, because GitHub is case-sensitive and Windows isn't.
Run from the repository root: python tools/check_links.py
"""

import posixpath
import re
import subprocess
import sys

TRACKED = set(subprocess.run(["git", "ls-files"], capture_output=True, text=True, check=True).stdout.splitlines())
DIRS = {posixpath.dirname(p) for p in TRACKED}
while "" not in DIRS and DIRS:
    DIRS |= {posixpath.dirname(d) for d in DIRS}
LINK = re.compile(r"\]\(\s*<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\s*\)|(?:src|href)=\"([^\"]+)\"")


def targets(text):
    text = re.sub(r"```.*?```", "", text, flags=re.S)
    text = re.sub(r"`[^`\n]*`", "", text)
    for m in LINK.finditer(text):
        yield m.group(1) or m.group(2)


def main():
    pages = sorted(p for p in TRACKED if p == "README.md" or (p.startswith("docs/") and p.endswith(".md")))
    bad = []
    for page in pages:
        with open(page, encoding="utf-8") as f:
            text = f.read()
        for t in targets(text):
            if re.match(r"[a-z][a-z0-9+.-]*:", t, re.I) or t.startswith("#"):
                continue
            path = t.split("#")[0].split("?")[0]
            full = posixpath.normpath(posixpath.join(posixpath.dirname(page), path)).rstrip("/")
            if full not in TRACKED and full not in DIRS:
                bad.append(f"{page}: {t} is not a file in the repository (letter case counts)")
    print("\n".join(bad) or f"links ok in {len(pages)} pages")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
