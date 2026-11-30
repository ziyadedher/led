"""Render the case assembly to PNGs with Blender (Workbench engine).

Run by case.py --renders:  blender -b --factory-startup -P render.py -- <stl dir> <out dir>
"""
import json
import math
import sys
from pathlib import Path

import bpy
from mathutils import Vector

src, out = map(Path, sys.argv[sys.argv.index("--") + 1:])
tilt = json.loads((src / "pose.json").read_text())["tilt"]

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine = "BLENDER_WORKBENCH"
scene.display.shading.light = "STUDIO"
scene.display.shading.color_type = "OBJECT"
scene.display.shading.show_shadows = True
scene.display.shading.show_cavity = True
scene.display.shading.cavity_type = "BOTH"
scene.render.film_transparent = False
scene.world = bpy.data.worlds.new("w")
scene.world.color = (0.94, 0.94, 0.92)
scene.render.resolution_x, scene.render.resolution_y = 1600, 1200

COLORS = {
    "panel": (0.08, 0.08, 0.09, 1), "frame": (0.92, 0.55, 0.25, 1), "shell": (0.95, 0.62, 0.32, 1),
    "foot_l": (0.35, 0.36, 0.38, 1), "foot_r": (0.35, 0.36, 0.38, 1),
    "controller": (0.15, 0.42, 0.25, 1), "controls": (0.18, 0.35, 0.6, 1),
}
root = bpy.data.objects.new("root", None)
scene.collection.objects.link(root)
objs = {}
for name, color in COLORS.items():
    bpy.ops.wm.stl_import(filepath=str(src / f"{name}.stl"))
    o = bpy.context.selected_objects[0]
    o.name = name
    o.color = color
    o.parent = root
    objs[name] = o
# Case coordinates (+y up, +z toward the viewer) -> Blender (+z up), standing (tilt from pose.json, 0 = upright).
root.rotation_euler = (math.radians(90 - tilt), 0, 0)

cam_data = bpy.data.cameras.new("cam")
cam_data.lens = 60
cam = bpy.data.objects.new("cam", cam_data)
scene.collection.objects.link(cam)
scene.camera = cam


def shoot(name, direction, hide=(), offsets=None):
    """Aim along `direction` (from the target toward the camera) and back off until everything visible fits."""
    for o in objs.values():
        o.hide_render = o.name in hide
        o.location = Vector(offsets.get(o.name, (0, 0, 0))) if offsets else Vector((0, 0, 0))
    bpy.context.view_layer.update()
    pts = [o.matrix_world @ Vector(c) for o in objs.values() if not o.hide_render for c in o.bound_box]
    lo = Vector((min(p.x for p in pts), min(p.y for p in pts), min(p.z for p in pts)))
    hi = Vector((max(p.x for p in pts), max(p.y for p in pts), max(p.z for p in pts)))
    center, radius = (lo + hi) / 2, (hi - lo).length / 2
    fov = 2 * math.atan(cam_data.sensor_width / (2 * cam_data.lens)) * 0.75  # 4:3 frame, fit the height
    d = Vector(direction).normalized()
    cam.location = center + d * (radius / math.tan(fov / 2) * 1.05)
    cam.rotation_euler = (center - cam.location).to_track_quat("-Z", "Y").to_euler()
    scene.render.filepath = str(out / f"{name}.png")
    bpy.ops.render.render(write_still=True)


# Directions in Blender coordinates (+z up, the panel faces -y).
shoot("front", (0.45, -1, 0.45))
shoot("back", (-0.5, 1, 0.45))
shoot("side-controls", (-1, -0.35, 0.25))
shoot("inside", (-0.45, 1, 0.6), hide=("shell",))
# Offsets are in case coordinates (applied under the root's rotation).
shoot("bottom-usb", (0.25, -0.55, -0.6))
shoot("exploded", (-0.9, 1, 0.6), offsets={
    "panel": (0, 0, 70), "frame": (0, 0, 35), "shell": (0, 0, -40), "controller": (0, 0, -90),
    "controls": (-70, 0, -40), "foot_l": (0, -70, -40), "foot_r": (0, -70, -40),
})
