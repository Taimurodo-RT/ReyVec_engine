"""Выгружает модели проекта Unreal в .glb для движка ReyVec.

Запускает его scripts/unreal.ps1 внутри самого Unreal (командный режим, без окна):
другие программы формат моделей Unreal не читают. Проект только читается, ничего
в нём не сохраняется. Настройки приходят переменными среды:

REYVEC_OUT    куда складывать;
REYVEC_ANIMS  1 — выгружать и анимации (каждая — отдельный .glb со своей моделью);
REYVEC_LIMIT  сколько треугольников рисует движок: у модели тяжелее берётся
              следующая упрощённая копия (LOD), если она есть.
"""

import json
import os
import struct
import time

import unreal

OUT = os.environ["REYVEC_OUT"]
ANIMS = os.environ.get("REYVEC_ANIMS", "1") == "1"
LIMIT = int(os.environ.get("REYVEC_LIMIT", "16384"))
MAX_LODS = 8


def say(text):
    # По слову «ReyVec:» unreal.ps1 отбирает строки для показа.
    unreal.log("ReyVec: " + text)


def option(options, name, value):
    """В разных версиях Unreal наборы настроек чуть разные: чего нет, то пропускаем."""
    try:
        options.set_editor_property(name, value)
    except Exception as e:  # noqa: BLE001 — вид ошибки у Unreal тоже меняется
        unreal.log("ReyVec-настройка {}: {}".format(name, e))


def enum(kind, *names):
    """Первое из имён, которое есть в перечислении Unreal."""
    values = getattr(unreal, kind, None)
    for name in names:
        if hasattr(values, name):
            return getattr(values, name)
    return None


def make_options(lod):
    options = unreal.GLTFExportOptions()
    option(options, "default_level_of_detail", lod)
    option(options, "export_vertex_skin_weights", True)
    option(options, "export_animation_sequences", True)
    option(options, "export_preview_mesh", True)
    # Цвета вершин в играх на Unreal обычно служебные, а glTF красит ими модель.
    option(options, "export_vertex_colors", False)
    option(options, "use_mesh_quantization", False)
    for name, value in (
        ("texture_image_format", enum("GLTFTextureImageFormat", "PNG")),
        ("bake_material_inputs", enum("GLTFMaterialBakeMode", "USE_MESH_DATA", "SIMPLE")),
        ("default_material_bake_size", enum("GLTFMaterialBakeSizePOT", "POT_1024")),
        ("export_material_variants", enum("GLTFMaterialVariantMode", "NONE")),
    ):
        if value is not None:
            option(options, name, value)
    return options


def triangles(path):
    """Сколько треугольников в готовом .glb."""
    with open(path, "rb") as f:
        magic, _, _, size, _ = struct.unpack("<4sIIII", f.read(20))
        if magic != b"glTF":
            raise ValueError("не .glb")
        root = json.loads(f.read(size).decode("utf-8"))
    count = 0
    for mesh in root.get("meshes", []):
        for part in mesh["primitives"]:
            accessor = part.get("indices", part["attributes"]["POSITION"])
            count += root["accessors"][accessor]["count"] // 3
    return count


def write(asset, path, lod):
    """Выгрузить во временный файл: оборванный запуск не оставит битую модель."""
    temp = path[: -len(".glb")] + ".part.glb"
    if os.path.exists(temp):
        os.remove(temp)
    unreal.GLTFExporter.export_to_gltf(asset, temp, make_options(lod), set())
    if not os.path.exists(temp):
        raise RuntimeError("Unreal не записал файл")
    return temp, triangles(temp)


def export(asset, path):
    """Ответ: сколько треугольников получилось."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    temp, count = write(asset, path, 0)
    if count == 0:
        os.remove(temp)
        raise RuntimeError("в модели нет треугольников")
    best = count
    os.replace(temp, path)
    for lod in range(1, MAX_LODS):
        if best <= LIMIT:
            break
        temp, count = write(asset, path, lod)
        if not 0 < count < best:
            # Копии кончились: Unreal повторяет последнюю.
            os.remove(temp)
            break
        best = count
        os.replace(temp, path)
    return best


def class_name(data):
    return str(data.asset_class_path.asset_name)


def main():
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    registry.search_all_assets(True)
    kinds = ["StaticMesh", "SkeletalMesh"] + (["AnimSequence"] if ANIMS else [])
    found = {kind: [] for kind in kinds}
    for data in registry.get_assets_by_path("/Game", recursive=True):
        kind = class_name(data)
        if kind in found:
            found[kind].append(data)
    work = [(kind, data) for kind in kinds for data in found[kind]]
    say(
        "моделей {}, с костями {}, анимаций {}".format(
            *(len(found.get(k, [])) for k in ("StaticMesh", "SkeletalMesh", "AnimSequence"))
        )
    )
    done, ready, heavy, failed = 0, 0, [], []
    started = time.time()
    for i, (kind, data) in enumerate(work):
        name = str(data.package_name)[len("/Game/") :]
        path = os.path.join(OUT, *name.split("/")) + ".glb"
        if os.path.exists(path):
            # Прошлый запуск уже выгрузил: продолжаем с места.
            ready += 1
            continue
        try:
            count = export(data.get_asset(), path)
            done += 1
            if count > LIMIT:
                heavy.append("{} — {}".format(name, count))
            say("{}/{} {} — треугольников {}".format(i + 1, len(work), name, count))
        except Exception as e:  # noqa: BLE001 — одна плохая модель не должна остановить всё
            failed.append("{} — {}".format(name, e))
            say("{}/{} {} — не вышло: {}".format(i + 1, len(work), name, e))
        if i % 20 == 19:
            # Память от прошлых моделей: в больших паках их тысячи.
            unreal.SystemLibrary.collect_garbage()
    lines = [
        "Выгружено {}, уже было {}, не вышло {}, за {} с".format(
            done, ready, len(failed), int(time.time() - started)
        )
    ]
    if heavy:
        lines += ["", "Тяжелее {} треугольников (движок не нарисует):".format(LIMIT)] + heavy
    if failed:
        lines += ["", "Не вышло:"] + failed
    os.makedirs(OUT, exist_ok=True)
    with open(os.path.join(OUT, "otchet.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    say(lines[0])
    say("ГОТОВО")


main()
