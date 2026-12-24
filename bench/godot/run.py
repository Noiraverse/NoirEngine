"""Runs some of Godot's own benchmarks in Godot and in NoirEngine, in turns.

    python bench/godot/run.py                       # everything, about half an hour
    python bench/godot/run.py --only physics        # the scenes with this in their name
    python bench/godot/run.py --steps-only          # without a window, for a computer without a card

The first run downloads Godot 4.8 and its benchmarks from GitHub, about 250 MB, into
target/bench/godot. Close other programs first. README.md says what is compared."""
import argparse
import hashlib
import io
import json
import math
import os
import platform
import re
import shutil
import statistics
import struct
import subprocess
import sys
import urllib.request
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
WINDOWS = os.name == "nt"
EXE = ".exe" if WINDOWS else ""

COMMIT = "ff8e67af1eac6054f011ee7137163b64bd0bf7fb"  # of godot-benchmarks, 12 November 2026
RELEASE = "https://github.com/godotengine/godot/releases/download/4.8-stable/"
EDITOR = {
    True: ("Godot_v4.8-stable_win64.exe", "a7e86c1dcbf8a1846f5f26c3d35a2bdd222459b5fc74c52f13f4422941e38001"),
    False: ("Godot_v4.8-stable_linux.x86_64", "df6cc1aa1dab73ae61bfe9607a4cbcd8e9d8312f1c2792bc7234c2c3bb3b8893"),
}[WINDOWS]
PLAYER = {
    True: ("templates/windows_release_x86_64.exe", "582330ed96d4981bc408e6db5cf2c46033c5e46c43254f229a6ab1ee1711f9eb"),
    False: ("templates/linux_release.x86_64", "b82e14a8372e07ac58abf333459175bbe2c156e2c66258390dcc7adb4900a535"),
}[WINDOWS]

STEPS = 600
# Of ours: the name in Godot's benchmarks, and what it is.
PHYSICS = {
    "physics/rigid_body_2d/2000_rigid_body_2d_squares": "2,000 squares fall into a pit",
    "physics/rigid_body_2d/2000_rigid_body_2d_circles": "2,000 circles fall into a pit",
    "physics/rigid_body_2d/2000_rigid_body_2d_mixed": "2,000 squares and circles",
    "physics/rigid_body_3d/2000_rigid_body_3d_boxes": "2,000 boxes in 3D",
    "physics/rigid_body_3d/2000_rigid_body_3d_spheres": "2,000 balls in 3D",
    "physics/rigid_body_3d/2000_rigid_body_3d_mixed": "2,000 boxes and balls in 3D",
    "physics/area_3d/1000_area_3d": "1,000 moving sensors among 2,000 things in 3D",
}
DRAWING = {
    "rendering/bunnymark/bunnymark_sprite2d_5000": "5,000 bouncing bunnies",
    "rendering/bunnymark/bunnymark_sprite2d_10000": "10,000 bouncing bunnies",
    "rendering/bunnymark/bunnymark_sprite2d_20000": "20,000 bouncing bunnies",
    "rendering/polygon_sprite_2d/5000_sprite_2d": "5,000 large pictures that stand still",
    "rendering/particles_2d/few_cpuparticles2d_nodes_with_many_particles": "100 emitters with 1,000 particles each",
    "rendering/particles_2d/many_cpuparticles2d_nodes_with_few_particles": "1,000 emitters with 100 particles each",
    "rendering/culling/basic_cull": "10,000 meshes without light",
    "rendering/culling/dynamic_cull": "10,000 meshes that all move",
    "rendering/culling/dynamic_rotate_cull": "10,000 meshes that all turn",
    "rendering/culling/directional_light_cull": "10,000 meshes with sun and shadows",
}


def run(args, **options):
    done = subprocess.run([str(a) for a in args], capture_output=True, text=True, encoding="utf-8", errors="replace", **options)
    return done.returncode, done.stdout + done.stderr


def checked(data, want, what):
    if hashlib.sha256(data).hexdigest() != want:
        sys.exit(f"{what} isn't the file that this script was written for.")
    return data


class Web(io.RawIOBase):
    """A file on the web, read in parts. Godot's templates are 1.4 GB, and one of them is enough."""

    def __init__(self, url):
        r = urllib.request.urlopen(urllib.request.Request(url, headers={"Range": "bytes=0-0"}))
        self.url, self.size, self.at = r.geturl(), int(r.headers["Content-Range"].split("/")[1]), 0

    def readable(self):
        return True

    def seekable(self):
        return True

    def tell(self):
        return self.at

    def seek(self, to, how=0):
        self.at = [0, self.at, self.size][how] + to
        return self.at

    def readinto(self, out):
        n = min(len(out), self.size - self.at)
        if n <= 0:
            return 0
        ask = {"Range": f"bytes={self.at}-{self.at + n - 1}"}
        data = urllib.request.urlopen(urllib.request.Request(self.url, headers=ask)).read()
        out[: len(data)] = data
        self.at += len(data)
        return len(data)


def get_godot(work):
    """Downloads Godot and its benchmarks once, and exports them with Godot's release player."""
    player = os.path.join(work, "player", "fair" + EXE)
    scenes = os.path.join(work, "scenes.json")
    if os.path.isfile(player) and os.path.isfile(scenes):
        return player, scenes
    os.makedirs(os.path.dirname(player), exist_ok=True)
    print("Downloading Godot 4.8 and its benchmarks from GitHub", flush=True)
    editor = os.path.join(work, EDITOR[0])
    data = urllib.request.urlopen(RELEASE + EDITOR[0] + ".zip").read()
    zipfile.ZipFile(io.BytesIO(checked(data, EDITOR[1], EDITOR[0]))).extract(EDITOR[0], work)
    templates = io.BufferedReader(Web(RELEASE + "Godot_v4.8-stable_export_templates.tpz"), 1 << 22)
    with open(player, "wb") as f:
        f.write(checked(zipfile.ZipFile(templates).read(PLAYER[0]), PLAYER[1], PLAYER[0]))
    for exe in [editor, player]:
        os.chmod(exe, 0o755)
    data = urllib.request.urlopen(f"https://codeload.github.com/godotengine/godot-benchmarks/zip/{COMMIT}").read()
    zipfile.ZipFile(io.BytesIO(data)).extractall(work)
    project = os.path.join(work, "project")
    shutil.rmtree(project, ignore_errors=True)
    os.rename(os.path.join(work, "godot-benchmarks-" + COMMIT), project)

    print("Exporting them", flush=True)
    shutil.copy(os.path.join(HERE, "fair.gd"), project)
    with open(os.path.join(project, "fair.tscn"), "w") as f:
        f.write('[gd_scene load_steps=2 format=3]\n[ext_resource type="Script" path="res://fair.gd" id="1"]\n'
                '[node name="Fair" type="Node"]\nscript = ExtResource("1")\n')
    settings = os.path.join(project, "project.godot")
    with open(settings) as f:
        text = f.read()
    with open(settings, "w") as f:
        f.write(text.replace("res://main.tscn", "res://fair.tscn"))
    system = "Windows Desktop" if WINDOWS else "Linux"
    with open(os.path.join(project, "export_presets.cfg"), "w") as f:
        f.write(f'[preset.0]\nname="fair"\nplatform="{system}"\nrunnable=true\nexport_filter="all_resources"\n'
                'include_filter=""\nexclude_filter=""\nexport_path=""\n[preset.0.options]\n')
    said = ""
    for args in [["--import"], ["res://fair.tscn", "--", "list"], ["--export-pack", "fair", os.path.join(work, "player", "fair.pck")]]:
        said += run([editor, "--headless", "--path", project, *args])[1]
    if not (os.path.isfile(scenes) and os.path.isfile(os.path.join(work, "player", "fair.pck"))):
        sys.exit("Godot couldn't export its benchmarks:\n" + said[-3000:])
    return player, scenes


# ---- NoirEngine's side, from the places and colours that Godot's scenes have ----

SPOTS = {"Position": "xy", "Transform": "xyz"}


def thing(name, kind, at, *parts):
    spot = " ".join(f"{a}={round(v, 5)}" for a, v in zip(SPOTS[kind], at))
    return f"[{name}]\n{kind} {spot}\n" + "".join(p + "\n" for p in parts)


def physics_2d(things):
    out = "noir-scene 1\nview 1920 1080\ngravity 0 980\n"
    for name, x, turn in [("right", 1600, -0.1), ("left", -1600, 0.1)]:
        # Godot's walls are half planes. A box of 40,000 x 1,000 with its top on the same line does the same.
        at = (x - 500 * math.sin(turn), 500 * math.cos(turn))
        out += thing(name, "Position", at, f"Angle deg={math.degrees(turn):.6f}", "Body kind=fixed", "Collider w=40000 h=1000 friction=1")
    for i, (_, at, shape) in enumerate(things):
        size = "w=20 h=20" if shape == "box" else "shape=ball r=10"
        out += thing(f"b{i}", "Position", at, "Body", f"Collider {size} friction=1")
    return out, None


def size_3d(shape):
    return {"box": "shape=box w=1 h=1 d=1", "ball": "shape=ball r=0.5"}.get(shape[0]) or f"shape=capsule r={shape[1]} h={shape[2]}"


def physics_3d(things):
    out = "noir-scene 1\n[camera]\nCamera3d y=20 z=20\n"
    turn, c, s = math.degrees(0.2), math.cos(0.2), math.sin(0.2)
    # A wall is a box of 200 x 50 x 200 whose top goes through the same line.
    for name, at, how in [
        ("east", (20 + 25 * s, -25 * c, 0), f"roll={turn:.6f}"), ("west", (-20 - 25 * s, -25 * c, 0), f"roll={-turn:.6f}"),
        ("south", (0, -25 * c, 20 + 25 * s), f"pitch={-turn:.6f}"), ("north", (0, -25 * c, -20 - 25 * s), f"pitch={turn:.6f}"),
    ]:
        x, y, z = (round(v, 5) for v in at)
        out += f"[{name}]\nTransform x={x} y={y} z={z} {how}\nBody kind=fixed\nCollider3d w=200 h=50 d=200 friction=1\n"
    for i, (_, at, *shape) in enumerate(things):
        out += thing(f"b{i}", "Transform", at, "Body", f"Collider3d {size_3d(shape)} friction=1")
    return out, None


def areas(things):
    out = "noir-scene 1\n[camera]\nCamera3d y=20 z=20\n[clock]\nClock\n"
    for i, (kind, at, *shape) in enumerate(things):
        if kind == "Area3D":
            out += thing(f"a{i}", "Transform", at, "Body kind=kinematic", f"Collider3d {size_3d(shape)} sensor=true", "Area")
        else:
            out += thing(f"b{i}", "Transform", at, "Body kind=fixed", f"Collider3d {size_3d(shape)}")
    return out, """component Area
component Clock seconds=0

on tick
  for area in all Area
    clock.seconds += dt
    area.Transform.x += sin(clock.seconds) * 4
    area.Transform.z += cos(clock.seconds) * 4
"""


def bunnies(scene):
    out = "noir-scene 1\nview 1920 1080\nclear #4d4d4d\n[camera]\nPosition\nCamera2d\n"
    for i, ((vx, vy), color) in enumerate(zip(scene["speeds"], scene["colors"])):
        out += thing(f"b{i}", "Position", (0, 0), f"Velocity x={vx:.4f} y={vy:.4f}", f"Sprite w=32 h=32 color=#{color}", "Image file=images/bunny.png", "Bunny")
    return out, """component Bunny

on tick
  for bunny in all Bunny
    if abs(bunny.x) > 400
      bunny.vx = -bunny.vx
    if bunny.y > 400
      bunny.y -= 2 * (bunny.y - 400)
      bunny.vy = -bunny.vy
    bunny.vy += 980 * dt
"""


def pictures(scene):
    out = "noir-scene 1\nview 1920 1080\nclear #4d4d4d\n[camera]\nPosition\nCamera2d\n"
    for i, at in enumerate(scene["at"]):
        out += thing(f"p{i}", "Position", at, "Sprite w=256 h=256", "Image file=images/icon.png")
    return out, None


def particles(scene):
    each = 100_000 // len(scene["things"])
    out = "noir-scene 1\nview 1920 1080\nclear #4d4d4d\n[camera]\nPosition\nCamera2d\n"
    for i, (_, at) in enumerate(scene["things"]):
        out += thing(f"e{i}", "Position", at, f"Emitter rate={each / 3:.4f} life=3 speed=100 spread=360 gravity=0 size=1 start=#ffffff end=#ffffff seed={i + 1}")
    return out, None


def meshes(scene, how):
    out = "noir-scene 1\nview 1920 1080\nclear #000000\n[camera]\nCamera3d x=0 y=0 z=0.873609 tx=0 ty=0 tz=-10 fov=75 near=0.05 far=200\n"
    if how != "plain":
        out += "[sky]\nSky top=#ffffff horizon=#808080 ground=#000000\n"
    # The other scenes have no light but the sky, so their sun shines up from below at nothing.
    out += "[sun]\nSun " + ("x=-0.24380 y=-0.56464 z=-0.78848 ambient=1" if how == "sun" else "x=0 y=1 z=0 ambient=1 shadows=false") + "\n"
    count = len(scene["objects"])
    for i, at in enumerate(scene["objects"]):
        x, y, z = (round(v, 5) for v in at)
        own = f"Object x={x} y={y} angle={i * 2 * math.pi / count:.6f}\n" if how in ("move", "turn") else ""
        out += f"[m{i}]\nTransform x={x} y={y} z={z}\nMesh file=models/{i % 5}.glb\n{own}"
    start = "component Object x=0 y=0 angle=0\n\non tick\n  let now = sin(frame() * dt * 4) * 2\n  for m in all Object\n"
    rules = {
        "move": start + "    m.Transform.x = m.Object.x + sin(m.angle) * now\n    m.Transform.y = m.Object.y + cos(m.angle) * now\n",
        "turn": start + "    m.Transform.pitch = m.angle * now * 180 / pi\n",
    }
    return out, rules.get(how)


def write_glb(path, mesh, color, unlit):
    """One of Godot's shapes as a glTF file. Godot's triangles go the other way round."""
    index = mesh["index"]
    index = [v for t in range(0, len(index), 3) for v in (index[t], index[t + 2], index[t + 1])]
    at, normal = ([v for p in mesh[k] for v in p] for k in ("at", "normal"))
    data = struct.pack(f"<{len(at)}f", *at) + struct.pack(f"<{len(normal)}f", *normal) + struct.pack(f"<{len(index)}I", *index)
    a, b = 4 * len(at), 4 * len(normal)
    n = len(mesh["at"])
    look = {"pbrMetallicRoughness": {"baseColorFactor": [*color, 1], "metallicFactor": 0, "roughnessFactor": 1}}
    if unlit:
        look["extensions"] = {"KHR_materials_unlit": {}}
    j = {
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
        "extensionsUsed": ["KHR_materials_unlit"] if unlit else None,
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "indices": 2, "material": 0}]}],
        "materials": [look], "buffers": [{"byteLength": len(data)}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": a}, {"buffer": 0, "byteOffset": a, "byteLength": b},
                        {"buffer": 0, "byteOffset": a + b, "byteLength": 4 * len(index)}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": n, "type": "VEC3",
             "min": [min(p[k] for p in mesh["at"]) for k in range(3)], "max": [max(p[k] for p in mesh["at"]) for k in range(3)]},
            {"bufferView": 1, "componentType": 5126, "count": n, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5125, "count": len(index), "type": "SCALAR"}],
    }
    j = {k: v for k, v in j.items() if v is not None}
    text = json.dumps(j).encode()
    text += b" " * (-len(text) % 4)
    with open(path, "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, 28 + len(text) + len(data)))
        f.write(struct.pack("<I4s", len(text), b"JSON") + text + struct.pack("<I4s", len(data), b"BIN\0") + data)


def write_games(work, scenes):
    with open(scenes) as f:
        scenes = json.load(f)
    shapes = scenes.pop("meshes")
    for name, scene in scenes.items():
        folder = os.path.join(work, "noir", name.split("/")[-1])
        os.makedirs(folder, exist_ok=True)
        if "rigid_body_2d" in name:
            text, rules = physics_2d(scene["things"])
        elif "rigid_body_3d" in name:
            text, rules = physics_3d(scene["things"])
        elif "area_3d" in name:
            text, rules = areas(scene["things"])
        elif "bunny" in name or "sprite_2d" in name:
            bunny = "bunny" in name
            os.makedirs(os.path.join(folder, "images"), exist_ok=True)
            shutil.copy(os.path.join(work, "project", "supplemental/bunny.png" if bunny else "icon.png"), os.path.join(folder, "images"))
            text, rules = bunnies(scene) if bunny else pictures(scene)
        elif "particles" in name:
            text, rules = particles(scene)
        else:
            os.makedirs(os.path.join(folder, "models"), exist_ok=True)
            for i, (shape, shader) in enumerate(zip(shapes, scene["shaders"])):
                color = [float(v) for v in re.search(r"vec3\((.*?)\)", shader)[1].split(",")]
                write_glb(os.path.join(folder, "models", f"{i}.glb"), shape, color, "unshaded" in shader)
            how = {"dynamic_cull": "move", "dynamic_rotate_cull": "turn", "directional_light_cull": "sun"}.get(name.split("/")[-1], "plain")
            text, rules = meshes(scene, how)
        with open(os.path.join(folder, "main.scene"), "w", newline="\n") as f:
            f.write(text)
        if rules:
            with open(os.path.join(folder, "main.na"), "w", newline="\n") as f:
                f.write(rules)


# ---- Playing them ----

def play_godot(player, name, frames, method):
    if frames:
        args = ["--fixed-fps", "60", "--resolution", "1920x1080", "--disable-vsync", "--rendering-method", method, "--", "window", name, frames]
    else:
        args = ["--headless", "--fixed-fps", "60", "--", "steps", name, STEPS]
    code, said = run([player, *args], cwd=os.path.dirname(player))
    found = re.search(r"^RESULT (.*)$", said, re.M)
    if not found:
        sys.exit(f"Godot ended with {code} in {name}:\n{said[-2000:]}")
    return json.loads(found[1])


def play_noir(noir, work, name, frames):
    folder = os.path.join(work, "noir", name.split("/")[-1])
    result = os.path.join(work, "result.json")
    args = [noir, "run", "--scene", folder, "--result", result]
    if frames:
        env = dict(os.environ, NOIR_BENCH_STATS="steps", NOIR_BENCH_SIZE="1920x1080")
        code, said = run([*args, "--frames", 60 + frames + 1], env=env)
        found = re.search(r'^\{"event":"frame_stats".*$|^\{.*"event":"frame_stats".*$', said, re.M)
        if code or not found:
            sys.exit(f"noir ended with {code} in {name}:\n{said[-2000:]}")
        s = json.loads(found[0])
        return {"mean": s["mean_ms"], "p50": s["p50_ms"], "p99": s["p99_ms"], "slowest": s["slowest_ms"], "split": s["split_ms"]}
    code, said = run([*args, "--headless", "--profile", "--checkpoint-every", 10**6, "--frames", STEPS])
    if code:
        sys.exit(f"noir ended with {code} in {name}:\n{said[-2000:]}")
    with open(result) as f:
        systems = json.load(f)["profile"]["systems"]
    return {"mean": sum(s["avg_ms"] for s in systems), "slowest": max(s["worst_ms"] for s in systems)}


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--noir", default=os.path.join(ROOT, "target", "release", "noir" + EXE), help="the noir to test, from a release build")
    p.add_argument("--work", default=os.path.join(ROOT, "target", "bench", "godot"), help="where the downloads and scenes go")
    p.add_argument("--only", default="", help="only scenes with this in their name")
    p.add_argument("--rounds", type=int, default=3)
    p.add_argument("--frames", type=int, default=600, help="drawn frames to time in each window, after 60 more")
    p.add_argument("--steps-only", action="store_true", help="physics only, without a window")
    p.add_argument("--godot-renderer", default="forward_plus", help="forward_plus (Godot's own choice), mobile or gl_compatibility")
    p.add_argument("--json", metavar="FILE", help="save every number")
    a = p.parse_args()
    if not os.path.isfile(a.noir):
        sys.exit("Build the engine first: cargo build --release")
    work = os.path.abspath(a.work)
    os.makedirs(work, exist_ok=True)
    player, scenes = get_godot(work)
    write_games(work, scenes)

    todo = [(n, t, False) for n, t in PHYSICS.items()] + [(n, t, True) for n, t in DRAWING.items() if not a.steps_only]
    todo = [t for t in todo if a.only in t[0]]
    times = {(n, e): [] for n, _, _ in todo for e in ("godot", "noir")}
    for r in range(a.rounds):
        for i, (name, _, window) in enumerate(todo):
            print(f"\rround {r + 1} of {a.rounds}, scene {i + 1} of {len(todo)}: {name.split('/')[-1]:60}", end="", file=sys.stderr, flush=True)
            sides = [("godot", lambda: play_godot(player, name, window and a.frames, a.godot_renderer)), ("noir", lambda: play_noir(a.noir, work, name, window and a.frames))]
            for side, play in sides if r % 2 == 0 else sides[::-1]:
                times[name, side].append(play())
    print(file=sys.stderr)

    version = run([a.noir, "--version"])[1].strip()
    print(f"{version} and Godot 4.8 (release player, {a.godot_renderer}) on {platform.system()} {platform.machine()}, median of {a.rounds} rounds, in ms. Lower is better.")
    for title, window in [("Physics, a step", False), ("Drawing, a whole frame", True)]:
        rows = [(n, t) for n, t, w in todo if w == window]
        if not rows:
            continue
        keys = ("mean", "p99", "slowest") if window else ("mean",)
        heads = {"mean": "", "p99": ", slowest 1%", "slowest": ", slowest"}
        print(f"\n| {title} | " + " | ".join(f"NoirEngine{heads[k]} | Godot{heads[k]}" for k in keys) + " | Godot / NoirEngine |")
        print("|---" * (2 + 2 * len(keys)) + "|")
        for name, about in rows:
            n, g = ({k: statistics.median(t[k] for t in times[name, e]) for k in keys} for e in ("noir", "godot"))
            print(f"| {about} | " + " | ".join(f"{n[k]:.2f} | {g[k]:.2f}" for k in keys) + f" | {g['mean'] / n['mean']:.1f} |")
    if a.json:
        with open(a.json, "w") as f:
            json.dump({"noir": version, "system": platform.platform(), "times": [{"scene": n, "engine": e, "rounds": t} for (n, e), t in times.items()]}, f, indent=1)


if __name__ == "__main__":
    main()
