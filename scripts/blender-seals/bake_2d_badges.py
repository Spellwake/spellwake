"""
Bake 26 companion 512x512 transparent-center 2D WebP portrait badges directly from our
26 normalized portrait seal GLBs (with matching faceted 3D refractive gemstones and a uniform
transparent portrait aperture circle for zero-GPU UI lists, leaderboards, chat & Low mode).

Outputs:
  work/portrait-seals-2d/<id>.webp       (26 crisp 512x512 RGBA WebP frames, ~35-55 KB each)
  work/portrait-seals-2d/manifest.json   (exact canonical CSS avatar circle ratios)
"""

import json
import math
import os
import time
import bmesh
import bpy

REPO_ROOT = os.environ.get(
    "SPELLWAKE_REPO_ROOT",
    os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..")),
)
GLB_DIR = os.path.join(REPO_ROOT, "work", "portrait-seals-glb")
OUT_DIR = os.path.join(REPO_ROOT, "work", "portrait-seals-2d")
os.makedirs(OUT_DIR, exist_ok=True)

ORTHO_SCALE = 2.08
CANONICAL_APERTURE_R = 0.600
RESOLUTION = 512

SEAL_IDS = [
    "default-unbadged",
    "ranked-bronze-4", "ranked-bronze-3", "ranked-bronze-2", "ranked-bronze-1",
    "ranked-silver-4", "ranked-silver-3", "ranked-silver-2", "ranked-silver-1",
    "ranked-gold-4", "ranked-gold-3", "ranked-gold-2", "ranked-gold-1",
    "ranked-platinum-4", "ranked-platinum-3", "ranked-platinum-2", "ranked-platinum-1",
    "ranked-diamond-4", "ranked-diamond-3", "ranked-diamond-2", "ranked-diamond-1",
    "ranked-mythic",
    "patreon-initiate", "patreon-adept", "patreon-mage", "patreon-archmage", "patreon-benefactor",
]

# Matching calibrated gem sockets from packages/rank-emblem/src/seal-gem-overlays.ts
# (cut, x3, y3, z3, rx, ry, ry_bot, crown_h, pav_h, body_rgb, fire_rgb, ior, rot_x_deg)
GEM_SOCKETS = {
    "ranked-bronze-1": [
        ("diamond", 0.0, 0.732, 0.036, 0.111, 0.162, None, 0.038, 0.020, (1.0, 0.56, 0.12), (1.0, 0.78, 0.25), 2.35, -2.5),
    ],
    "ranked-silver-1": [
        ("diamond", 0.0, 0.664, 0.072, 0.109, 0.153, None, 0.036, 0.020, (0.90, 0.96, 1.0), (0.85, 0.94, 1.0), 2.42, -6.0),
    ],
    "ranked-gold-1": [
        ("diamond", 0.0, 0.675, 0.054, 0.110, 0.155, None, 0.038, 0.020, (1.0, 0.84, 0.24), (1.0, 0.91, 0.52), 2.40, -1.5),
    ],
    "ranked-platinum-1": [
        ("diamond", 0.0, 0.777, 0.064, 0.120, 0.165, None, 0.038, 0.020, (0.38, 0.96, 0.98), (0.72, 1.0, 1.0), 2.32, -3.5),
    ],
    "ranked-diamond-1": [
        ("diamond", 0.0, 0.752, 0.028, 0.114, 0.152, None, 0.024, 0.014, (0.16, 0.72, 1.0), (0.28, 0.78, 1.0), 1.88, -15.5),
    ],
    "ranked-mythic": [
        ("diamond", 0.0, 0.742, 0.112, 0.072, 0.104, None, 0.025, 0.014, (1.0, 0.42, 0.06), (1.0, 0.58, 0.12), 1.84, -11.5),
        ("hex-round", 0.0, -0.722, 0.130, 0.149, 0.149, None, 0.044, 0.024, (0.90, 0.10, 0.08), (1.0, 0.62, 0.14), 1.84, 0.0),
    ],
    "patreon-initiate": [
        ("diamond", 0.0, 0.683, 0.094, 0.064, 0.080, None, 0.028, 0.014, (0.88, 0.56, 0.28), (1.0, 0.78, 0.52), 1.80, -4.5),
    ],
    "patreon-adept": [
        ("teardrop", 0.0, 0.662, 0.070, 0.068, 0.111, None, 0.044, 0.016, (0.86, 0.95, 0.99), (0.95, 0.99, 1.0), 1.56, -7.5),
    ],
    "patreon-mage": [
        ("diamond", 0.001, 0.696, 0.056, 0.064, 0.087, None, 0.019, 0.012, (0.0, 0.86, 1.0), (0.14, 0.92, 1.0), 1.84, -6.0),
    ],
    "patreon-archmage": [
        ("kite", 0.0, 0.710, 0.068, 0.044, 0.105, 0.125, 0.021, 0.012, (0.58, 0.76, 1.0), (0.72, 0.85, 1.0), 1.88, -3.5),
    ],
    "patreon-benefactor": [
        ("hexagon", 0.0, 0.718, 0.058, 0.083, 0.135, None, 0.023, 0.014, (0.87, 0.04, 0.16), (0.92, 0.10, 0.20), 1.82, -3.5),
    ],
}


def add_faceted_gem(spec, created_objs):
    cut, x3, y3, z3, rx, ry, ry_bot, crown_h, pav_h, body_rgb, fire_rgb, ior, rot_x_deg = spec
    ry_b = ry_bot if ry_bot is not None else ry

    if cut == "teardrop":
        bpy.ops.mesh.primitive_uv_sphere_add(segments=24, ring_count=16, radius=1.0, location=(0, 0, 0))
        gem_obj = bpy.context.active_object
        for v in gem_obj.data.vertices:
            t_up = max(0.0, v.co.z)
            taper = 1.0 - 0.62 * (t_up ** 1.45)
            v.co.x = v.co.x * rx * taper
            v.co.z = v.co.z * ry * (1.08 if v.co.z > 0 else 0.92)
            v.co.y = v.co.y * (crown_h + pav_h) * (0.68 if v.co.y < 0 else 0.35)
        gem_obj.data.update()
        gem_obj.location = (x3, -z3, y3)
        gem_obj.rotation_euler = (math.radians(rot_x_deg), 0.0, 0.0)
        mat = bpy.data.materials.new(f"GemPearlMat_{cut}")
        bsdf = mat.node_tree.nodes["Principled BSDF"]
        bsdf.inputs["Base Color"].default_value = (*body_rgb, 1.0)
        bsdf.inputs["Metallic"].default_value = 0.08
        bsdf.inputs["Roughness"].default_value = 0.07
        bsdf.inputs["Coat Weight"].default_value = 1.0
        bsdf.inputs["Coat Roughness"].default_value = 0.03
        bsdf.inputs["Emission Color"].default_value = (*fire_rgb, 1.0)
        bsdf.inputs["Emission Strength"].default_value = 0.32
        gem_obj.data.materials.append(mat)
        created_objs.append(gem_obj)
        return

    # Build crisp flat-shaded brilliant cut in Blender space (X=right, -Y=front, Z=up)
    if cut == "hex-round":
        bm = bmesh.new()
        hex_offset = math.pi / 2.0
        g12 = [
            bm.verts.new((math.cos(hex_offset + k * 2 * math.pi / 12) * rx, 0.0, math.sin(hex_offset + k * 2 * math.pi / 12) * ry))
            for k in range(12)
        ]
        sh = [
            bm.verts.new((math.cos(hex_offset + i * 2 * math.pi / 6) * rx * 0.80, -crown_h * 0.44, math.sin(hex_offset + i * 2 * math.pi / 6) * ry * 0.80))
            for i in range(6)
        ]
        tb = [
            bm.verts.new((math.cos(hex_offset + i * 2 * math.pi / 6) * rx * 0.48, -crown_h, math.sin(hex_offset + i * 2 * math.pi / 6) * ry * 0.48))
            for i in range(6)
        ]
        sm = [
            bm.verts.new((0.5 * (sh[i].co.x + sh[(i + 1) % 6].co.x) * 0.90, -crown_h * 0.72, 0.5 * (sh[i].co.z + sh[(i + 1) % 6].co.z) * 0.90))
            for i in range(6)
        ]
        v_top = bm.verts.new((0.0, -(crown_h * 1.14), 0.0))
        v_bot = bm.verts.new((0.0, pav_h, 0.0))
        for i in range(6):
            j = (i + 1) % 6
            g0, gm, g1 = g12[i * 2], g12[i * 2 + 1], g12[(j * 2) % 12]
            for tri in (
                (v_top, tb[i], tb[j]),
                (tb[i], sm[i], tb[j]),
                (tb[i], sh[i], sm[i]),
                (tb[j], sm[i], sh[j]),
                (sh[i], gm, sm[i]),
                (sm[i], gm, sh[j]),
                (g0, gm, sh[i]),
                (gm, g1, sh[j]),
                (gm, g0, v_bot),
                (g1, gm, v_bot),
            ):
                try:
                    f = bm.faces.new(tri)
                    f.smooth = False
                except ValueError:
                    pass
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        me = bpy.data.meshes.new(f"GemMesh_{cut}")
        bm.to_mesh(me)
        bm.free()
    else:
        if cut == "kite":
            ring2d = [(0.0, ry), (-rx, 0.0), (0.0, -ry_b), (rx, 0.0)]
        elif cut == "hexagon":
            ring2d = [(0.0, ry), (-rx, ry * 0.58), (-rx, -ry * 0.58), (0.0, -ry), (rx, -ry * 0.58), (rx, ry * 0.58)]
        else:
            sides = 16 if cut == "round" else (8 if cut == "octagon" else 4)
            offset = math.pi / 16.0 if cut == "round" else (math.pi / 8.0 if cut == "octagon" else math.pi / 2.0)
            ring2d = [(math.cos(offset + i * 2 * math.pi / sides) * rx, math.sin(offset + i * 2 * math.pi / sides) * ry) for i in range(sides)]

        n = len(ring2d)
        table_scale = 0.40 if n == 4 else (0.36 if n == 6 else (0.54 if n >= 12 else 0.50))
        star_scale = 0.72 if n == 4 else 0.76

        bm = bmesh.new()
        # Front is -Y in Blender
        girdle = [bm.verts.new((px, 0.0, pz)) for (px, pz) in ring2d]
        table = [bm.verts.new((px * table_scale, -crown_h, pz * table_scale)) for (px, pz) in ring2d]
        star = [
            bm.verts.new((
                0.5 * (ring2d[i][0] + ring2d[(i + 1) % n][0]) * star_scale,
                -crown_h * 0.56,
                0.5 * (ring2d[i][1] + ring2d[(i + 1) % n][1]) * star_scale,
            ))
            for i in range(n)
        ]
        apex_lift = 1.16 if n == 6 else (1.13 if n == 4 else 1.08)
        v_top = bm.verts.new((0.0, -(crown_h * apex_lift), 0.0))
        v_bot = bm.verts.new((0.0, pav_h, 0.0))

        for i in range(n):
            j = (i + 1) % n
            for tri in (
                (v_top, table[i], table[j]),
                (table[i], star[i], table[j]),
                (table[i], girdle[i], star[i]),
                (table[j], star[i], girdle[j]),
                (girdle[i], girdle[j], star[i]),
                (girdle[j], girdle[i], v_bot),
            ):
                try:
                    f = bm.faces.new(tri)
                    f.smooth = False
                except ValueError:
                    pass

        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        me = bpy.data.meshes.new(f"GemMesh_{cut}")
        bm.to_mesh(me)
        bm.free()

    gem_obj = bpy.data.objects.new(f"Gem_{cut}", me)
    gem_obj.location = (x3, -z3, y3)
    gem_obj.rotation_euler = (math.radians(rot_x_deg), 0.0, 0.0)
    bpy.context.collection.objects.link(gem_obj)

    mat = bpy.data.materials.new(f"GemCrystalMat_{cut}")
    bsdf = mat.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*body_rgb, 1.0)
    bsdf.inputs["Metallic"].default_value = 0.24
    bsdf.inputs["Roughness"].default_value = 0.035
    bsdf.inputs["IOR"].default_value = ior
    bsdf.inputs["Coat Weight"].default_value = 1.0
    bsdf.inputs["Coat Roughness"].default_value = 0.015
    bsdf.inputs["Specular IOR Level"].default_value = 1.0
    bsdf.inputs["Emission Color"].default_value = (*fire_rgb, 1.0)
    bsdf.inputs["Emission Strength"].default_value = 0.12
    me.materials.append(mat)
    created_objs.append(gem_obj)


def setup_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "BLENDER_EEVEE"
    scene.render.resolution_x = RESOLUTION
    scene.render.resolution_y = RESOLUTION
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.look = "AgX - Medium High Contrast"
    scene.view_settings.exposure = 0.18

    # Balanced dark-studio reflections so metallics & faceted gemstones sparkle cleanly
    w = bpy.data.worlds.new("Studio2D")
    w.use_nodes = True
    w.node_tree.nodes["Background"].inputs["Color"].default_value = (0.14, 0.17, 0.24, 1.0)
    w.node_tree.nodes["Background"].inputs["Strength"].default_value = 1.25
    scene.world = w

    cam_d = bpy.data.cameras.new("Cam2D")
    cam_d.type = "ORTHO"
    cam_d.ortho_scale = ORTHO_SCALE
    cam = bpy.data.objects.new("Cam2D", cam_d)
    cam.location = (0.0, -4.0, 0.0)
    cam.rotation_euler = (math.radians(90.0), 0.0, 0.0)
    scene.collection.objects.link(cam)
    scene.camera = cam

    # Key + cool rim + warm fill for jeweler sparkle on both bezels and gemstones
    for name, energy, size, color, loc, rot in (
        ("KeyLight", 110.0, 2.2, (1.0, 0.96, 0.90), (1.3, -2.8, 1.8), (62, 0, 24)),
        ("FillLight", 55.0, 3.0, (0.76, 0.88, 1.0), (-1.7, -2.4, 0.6), (78, 0, -34)),
        ("RimSparkle", 75.0, 1.4, (1.0, 0.98, 0.94), (-0.4, -2.2, 2.4), (44, 0, -10)),
    ):
        ld = bpy.data.lights.new(name, "AREA")
        ld.energy = energy
        ld.size = size
        ld.color = color
        lo = bpy.data.objects.new(name, ld)
        lo.location = loc
        lo.rotation_euler = tuple(math.radians(a) for a in rot)
        scene.collection.objects.link(lo)

    return scene


def main():
    t0 = time.time()
    scene = setup_scene()
    tmp_png_dir = os.path.join(OUT_DIR, "_tmp_png")
    os.makedirs(tmp_png_dir, exist_ok=True)

    # Holdout circular punch disc (transparent alpha center hole at exact canonical R = 0.594
    # tucked just behind the inner bezel lip so sculpted V-brows, 6 o'clock shields, and rings
    # cleanly overlap the transparent portrait cutout!)
    for sid in SEAL_IDS:
        glb_path = os.path.join(GLB_DIR, f"{sid}.glb")
        bpy.ops.import_scene.gltf(filepath=glb_path)
        imported = [o for o in bpy.data.objects if o.type == "MESH"]

        created = list(imported)
        # Convert PortraitAperture directly into a transparent Holdout shader so the center is
        # cleanly alpha-punched while every sculpted front ornament (V-brows, 6 o'clock shields,
        # Mythic ruby, Patreon medallions) stays 100% opaque in front of the cutout!
        for o in imported:
            if o.name == "PortraitAperture":
                hmat = bpy.data.materials.new(f"Holdout_{sid}")
                hmat.use_nodes = True
                nt = hmat.node_tree
                nt.nodes.clear()
                ho = nt.nodes.new("ShaderNodeHoldout")
                out_n = nt.nodes.new("ShaderNodeOutputMaterial")
                nt.links.new(ho.outputs["Holdout"], out_n.inputs["Surface"])
                o.data.materials.clear()
                o.data.materials.append(hmat)

        # Attach matching faceted 3D gemstones
        for gspec in GEM_SOCKETS.get(sid, []):
            add_faceted_gem(gspec, created)

        png_path = os.path.join(tmp_png_dir, f"{sid}.png")
        scene.render.filepath = png_path
        bpy.ops.render.render(write_still=True)

        # Clean up per-seal objects & unused datablocks
        for o in created:
            if o.name in bpy.data.objects:
                bpy.data.objects.remove(o, do_unlink=True)
        for col in (bpy.data.meshes, bpy.data.materials, bpy.data.images):
            for x in list(col):
                if x.users == 0:
                    col.remove(x)

    # Write manifest with exact canonical CSS avatar aperture ratios
    manifest = {
        "resolution": RESOLUTION,
        "orthoScale": ORTHO_SCALE,
        "canonicalApertureRadiusWorld": CANONICAL_APERTURE_R,
        "apertureCenterRatio": [0.5, 0.5],
        "apertureRadiusRatio": round(CANONICAL_APERTURE_R / ORTHO_SCALE, 5),
        "apertureDiameterPercent": round((2.0 * CANONICAL_APERTURE_R / ORTHO_SCALE) * 100.0, 3),
        "seals": {sid: f"{sid}.webp" for sid in SEAL_IDS},
    }
    with open(os.path.join(OUT_DIR, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)

    print(f"[bake_2d_badges] Rendered {len(SEAL_IDS)} RGBA PNGs in {time.time()-t0:.1f}s -> converting to WebP...", flush=True)


if __name__ == "__main__":
    main()
