"""Makes the ready-made web player of a release: python tools/web_player.py OUT

It builds the player with tools/build-web.sh, puts it and its page into the
file OUT, and prints the SHA-256. A `noir` that is built with that in
NOIR_WEB_PLAYER exports games in Noira for the web without Rust. The file has
the form that `unpack_files` in crates/noir_rules/src/packed.rs reads.
"""

import hashlib
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / "web"

subprocess.run(["sh", str(ROOT / "tools/build-web.sh")], check=True, stdout=sys.stderr)
out = b"noir-files 1\n"
for file in WEB / "index.html", WEB / "pkg/noir_player.js", WEB / "pkg/noir_player_bg.wasm":
    for part in file.name.encode(), file.read_bytes():
        out += len(part).to_bytes(8, "little") + part
Path(sys.argv[1]).write_bytes(out)
print(hashlib.sha256(out).hexdigest())
