"""WorldCanvas 블렌더 템플릿 — 뼈대가 있는 메시와 애니메이션을 만들어 .glb 로 내보낸다.

실행 (블렌더 창 없이):
    worldcanvas blender tools/blender/template_model.py -o models/bend_demo.glb

`worldcanvas blender` 는 `blender --background --factory-startup --python <이 파일> -- <출력.glb>`
로 실행한다. 출력 경로는 sys.argv 의 '--' 뒤 첫 인자다. 이 파일을 복사해 build_scene() 만 바꾸면 된다.

블렌더는 Z-up 이지만 glTF 내보내기가 Y-up 으로 바꿔 준다 (export_yup 기본값).
3ds Max 로 가져갈 때도 같은 .glb 를 쓴다.
"""

import math
import sys

import bpy


def output_path() -> str:
    argv = sys.argv
    if "--" in argv and len(argv) > argv.index("--") + 1:
        return argv[argv.index("--") + 1]
    return "model.glb"


def clear_scene() -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)


def material(name: str, rgba: tuple) -> bpy.types.Material:
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    bsdf = m.node_tree.nodes.get("Principled BSDF")
    if bsdf is not None:
        bsdf.inputs["Base Color"].default_value = rgba
    m.diffuse_color = rgba
    return m


def make_armature(name: str, bones: list) -> bpy.types.Object:
    """bones: (이름, 머리, 꼬리, 부모 또는 None) — 좌표는 블렌더(Z-up)."""
    data = bpy.data.armatures.new(name)
    rig = bpy.data.objects.new(name, data)
    bpy.context.collection.objects.link(rig)
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="EDIT")
    for bone_name, head, tail, parent in bones:
        b = data.edit_bones.new(bone_name)
        b.head, b.tail = head, tail
        if parent:
            b.parent = data.edit_bones[parent]
    bpy.ops.object.mode_set(mode="OBJECT")
    return rig


def make_tube(name: str, radius: float, height: float, rings: int, sides: int) -> bpy.types.Object:
    """Z 축으로 선 원통 — 휘어지도록 고리를 여러 개 둔다."""
    verts, faces = [], []
    for r in range(rings + 1):
        z = height * r / rings
        for s in range(sides):
            a = 2 * math.pi * s / sides
            verts.append((radius * math.cos(a), radius * math.sin(a), z))
    for r in range(rings):
        for s in range(sides):
            a, b = r * sides + s, r * sides + (s + 1) % sides
            faces.append((a, b, b + sides, a + sides))
    faces.append(tuple(reversed(range(sides))))
    faces.append(tuple(rings * sides + s for s in range(sides)))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    return obj


def bind(obj: bpy.types.Object, rig: bpy.types.Object, weight_fn) -> None:
    """weight_fn(정점 좌표) -> {뼈 이름: 가중치}. 아마추어 모디파이어로 묶는다."""
    groups = {b.name: obj.vertex_groups.new(name=b.name) for b in rig.data.bones}
    for v in obj.data.vertices:
        for bone_name, w in weight_fn(v.co).items():
            if w > 0:
                groups[bone_name].add([v.index], w, "REPLACE")
    mod = obj.modifiers.new("Armature", "ARMATURE")
    mod.object = rig
    obj.parent = rig


def key_rotation(rig, bone_name: str, frames: list) -> None:
    """frames: (프레임, (x°, y°, z°))."""
    pb = rig.pose.bones[bone_name]
    pb.rotation_mode = "XYZ"
    for frame, (x, y, z) in frames:
        pb.rotation_euler = (math.radians(x), math.radians(y), math.radians(z))
        pb.keyframe_insert("rotation_euler", frame=frame)


def build_scene() -> None:
    """여기를 바꿔 원하는 모델을 만든다."""
    scene = bpy.context.scene
    scene.render.fps = 24
    scene.frame_start, scene.frame_end = 1, 49

    rig = make_armature(
        "Rig",
        [
            ("root", (0, 0, 0), (0, 0, 1), None),
            ("top", (0, 0, 1), (0, 0, 2), "root"),
        ],
    )
    tube = make_tube("Tube", radius=0.2, height=2.0, rings=8, sides=16)
    tube.data.materials.append(material("Body", (0.85, 0.45, 0.2, 1.0)))

    def weights(co):
        # 가운데(1m) 근처에서 부드럽게 넘어간다.
        t = min(max((co.z - 0.75) / 0.5, 0.0), 1.0)
        return {"root": 1.0 - t, "top": t}

    bind(tube, rig, weights)

    rig.animation_data_create()
    key_rotation(rig, "top", [(1, (0, 0, 0)), (25, (60, 0, 0)), (49, (0, 0, 0))])
    if rig.animation_data.action is not None:
        rig.animation_data.action.name = "bend"


def export(path: str) -> None:
    bpy.ops.export_scene.gltf(
        filepath=path,
        export_format="GLB",
        export_animations=True,
        export_skins=True,
    )
    print(f"내보냄: {path}")


if __name__ == "__main__":
    clear_scene()
    build_scene()
    export(output_path())
