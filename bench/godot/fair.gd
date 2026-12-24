# Runs one scene of Godot's own benchmarks and times it from the outside, the
# way NoirEngine's side is timed. run.py copies this file into the checkout.
#   -- list                      writes every scene in DUMP to ../scenes.json
#   -- steps CATEGORY/NAME N     N physics steps, for --headless --fixed-fps 60
#   -- window CATEGORY/NAME N    N drawn frames in a window, after 60 more
#                                (one more word is a file for a picture of the last)
extends Node

const DUMP := [
	"physics/rigid_body_2d/2000_rigid_body_2d_squares", "physics/rigid_body_2d/2000_rigid_body_2d_circles",
	"physics/rigid_body_2d/2000_rigid_body_2d_mixed", "physics/rigid_body_3d/2000_rigid_body_3d_boxes",
	"physics/rigid_body_3d/2000_rigid_body_3d_spheres", "physics/rigid_body_3d/2000_rigid_body_3d_mixed",
	"physics/area_3d/1000_area_3d", "rendering/bunnymark/bunnymark_sprite2d_5000",
	"rendering/bunnymark/bunnymark_sprite2d_10000", "rendering/bunnymark/bunnymark_sprite2d_20000",
	"rendering/polygon_sprite_2d/5000_sprite_2d", "rendering/culling/basic_cull", "rendering/culling/dynamic_cull",
	"rendering/culling/dynamic_rotate_cull", "rendering/culling/directional_light_cull",
	"rendering/particles_2d/few_cpuparticles2d_nodes_with_many_particles",
	"rendering/particles_2d/many_cpuparticles2d_nodes_with_few_particles",
]

var times := PackedInt64Array()
var left := -1
var warm := 0


func _ready() -> void:
	process_priority = 1000
	var args := OS.get_cmdline_user_args()
	await get_tree().process_frame
	await get_tree().process_frame
	if args[0] == "list":
		var out := {}
		for name in DUMP:
			var scene := await make(name)
			out[name] = describe(scene)
			scene.free()
		out["meshes"] = meshes()
		FileAccess.open("res://../scenes.json", FileAccess.WRITE).store_string(JSON.stringify(out, "", true, true))
		get_tree().quit()
		return
	if args[1] != "empty":
		await make(args[1])
	warm = 60 if args[0] == "window" else 0
	left = int(args[2]) + warm + 1


# The same call as in manager.gd, with the same seed.
func make(name: String) -> Node:
	seed(0x60d07)
	var bench = load("res://benchmarks/%s.gd" % name.get_base_dir()).new()
	var scene: Node = await bench.call("benchmark_" + name.get_file())
	add_child(scene)
	await get_tree().process_frame
	return scene


func _process(_delta: float) -> void:
	if left < 0:
		return
	times.append(Time.get_ticks_usec())
	left -= 1
	if left == 0:
		var gaps: Array[float] = []
		for i in range(warm + 1, times.size()):
			gaps.append((times[i] - times[i - 1]) / 1000.0)
		var mean := (times[-1] - times[warm]) / 1000.0 / gaps.size()
		gaps.sort()
		print("RESULT ", JSON.stringify({
			"mean": mean, "p50": gaps[gaps.size() / 2], "p99": gaps[int(gaps.size() * 0.99)], "slowest": gaps[-1],
			"godot": Engine.get_version_info().string, "debug": OS.is_debug_build(),
			"card": RenderingServer.get_video_adapter_name()}))
		var args := OS.get_cmdline_user_args()
		if args.size() > 3:
			await RenderingServer.frame_post_draw
			get_viewport().get_texture().get_image().save_png(args[3])
		get_tree().quit()


func shape(body: Node) -> Array:
	for c in body.get_children():
		if c is CollisionShape2D or c is CollisionShape3D:
			var s = c.shape
			if s is RectangleShape2D or s is BoxShape3D: return ["box"]
			if s is CircleShape2D or s is SphereShape3D: return ["ball"]
			return ["capsule", s.radius, s.height]
	return []


func describe(scene: Node) -> Dictionary:
	var out := {}
	if scene.get("object_xforms") != null and scene.objects:
		var colors := []
		for m in scene.meshes:
			colors.append(m.material.shader.code)
		out["objects"] = scene.object_xforms.map(func(t): return [t.origin.x, t.origin.y, t.origin.z])
		out["shaders"] = colors
		out["fov"] = scene.cam.fov
		return out
	if scene.get("speeds") != null:
		out["speeds"] = Array(scene.speeds).map(func(v): return [v.x, v.y])
		out["colors"] = Array(scene.hues).map(func(c): return c.to_html(false))
		return out
	if scene.get("instance_xforms") != null:
		out["at"] = scene.instance_xforms.map(func(t): return [t.origin.x, t.origin.y])
		return out
	var things := []
	for c in scene.get_children():
		if c is Camera2D or c is StaticBody2D or c is StaticBody3D or not (c is Node2D or c is Node3D):
			continue
		var p = c.position
		things.append([c.get_class(), [p.x, p.y] if c is Node2D else [p.x, p.y, p.z]] + shape(c))
	out["things"] = things
	return out


# The shapes of culling.gd as Godot makes them, for a glTF file each.
func meshes() -> Array:
	var out := []
	for m in [BoxMesh.new(), SphereMesh.new(), CapsuleMesh.new(), CylinderMesh.new(), PrismMesh.new()]:
		var a: Array = m.surface_get_arrays(0)
		out.append({"name": m.get_class(),
			"at": Array(a[Mesh.ARRAY_VERTEX]).map(func(v): return [v.x, v.y, v.z]),
			"normal": Array(a[Mesh.ARRAY_NORMAL]).map(func(v): return [v.x, v.y, v.z]),
			"index": Array(a[Mesh.ARRAY_INDEX])})
	return out
