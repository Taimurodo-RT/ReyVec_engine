//! Чужие форматы целиком: файл → `.glb` → так, как его прочтёт движок.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use glam::Vec3;
use reyvec_mesh_import::folder::{self, Folder, Unfolding};
use reyvec_mesh_import::{Pack, convert_file, pack::Progress};
use reyvec_sdf::model3d::{Model, from_bytes, pose_part};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("reyvec-import-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, data: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, data).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn read(glb: &[u8]) -> Model {
    from_bytes(glb, None, 1.0).unwrap()
}

fn bounds<'a>(points: impl IntoIterator<Item = &'a [Vec3; 3]>) -> (Vec3, Vec3) {
    points
        .into_iter()
        .flatten()
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(*p), hi.max(*p))
        })
}

/// TGA одного цвета: такие картинки движок сам не читает.
fn tga(color: [u8; 3]) -> Vec<u8> {
    let mut f = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, 24, 0];
    for _ in 0..4 {
        f.extend([color[2], color[1], color[0]]);
    }
    f
}

const OBJ: &str = "mtllib box.mtl\nv 0 0 0\nv 2 0 0\nv 2 3 0\nv 0 3 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
    usemtl wood\nf 1/1 2/2 3/3 4/4\nusemtl red\nf 1 3 2\n";

#[test]
fn obj_with_materials_and_a_picture() {
    let dir = Dir::new("obj");
    let path = dir.write("стул.obj", OBJ.as_bytes());
    // Картинка записана с чужим путём и другим окончанием, лежит в соседней папке.
    dir.write(
        "box.mtl",
        b"newmtl wood\nKd 1 1 1\nmap_Kd C:\\art\\Wood.psd\nnewmtl red\nKd 1 0 0\n",
    );
    dir.write("Textures/wood.tga", &tga([10, 200, 30]));
    let made = convert_file(&path).unwrap();
    assert!(made.notes.is_empty(), "{:?}", made.notes);
    let m = read(&made.glb);
    assert_eq!(m.triangle_count(), 3, "четырёхугольник — два треугольника");
    let (lo, hi) = bounds(m.parts.iter().flat_map(|p| &p.triangles));
    assert_eq!((lo, hi), (Vec3::ZERO, Vec3::new(2.0, 3.0, 0.0)));
    let wood = m.parts.iter().find(|p| p.material == "wood").unwrap();
    assert!(wood.texture.is_some());
    let red = m.parts.iter().find(|p| p.material == "red").unwrap();
    assert!(red.texture.is_none() && red.color[0] > 0.9 && red.color[1] < 0.01);
    // Низ картинки FBX/OBJ — у нас v = 1.
    for (t, uv) in wood.triangles.iter().zip(&wood.uvs) {
        for (p, uv) in t.iter().zip(uv) {
            assert!((uv.y - (1.0 - p.y / 3.0)).abs() < 1e-5);
        }
    }
}

/// Дверь 100×200 см, ось вверх — Z; узел поворачивается анимацией на 90° за секунду.
const DOOR: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXHeaderVersion: 1003
	FBXVersion: 7400
}
GlobalSettings:  {
	Version: 1000
	Properties70:  {
		P: "UpAxis", "int", "Integer", "",2
		P: "UpAxisSign", "int", "Integer", "",1
		P: "FrontAxis", "int", "Integer", "",1
		P: "FrontAxisSign", "int", "Integer", "",-1
		P: "CoordAxis", "int", "Integer", "",0
		P: "CoordAxisSign", "int", "Integer", "",1
		P: "UnitScaleFactor", "double", "Number", "",1
	}
}
Objects:  {
	Geometry: 100, "Geometry::door", "Mesh" {
		Vertices: *12 {
			a: 0,0,0,100,0,0,100,0,200,0,0,200
		}
		PolygonVertexIndex: *4 {
			a: 0,1,2,-4
		}
		GeometryVersion: 124
	}
	Model: 200, "Model::door", "Mesh" {
		Version: 232
		Properties70:  {
			P: "Lcl Rotation", "Lcl Rotation", "", "A",0,0,0
		}
	}
	Model: 201, "Model::UCX_door", "Mesh" {
		Version: 232
	}
	AnimationStack: 300, "AnimStack::Take|open", "" {
		Properties70:  {
			P: "LocalStart", "KTime", "Time", "",0
			P: "LocalStop", "KTime", "Time", "",46186158000
		}
	}
	AnimationLayer: 301, "AnimLayer::base", "" {
	}
	AnimationCurveNode: 302, "AnimCurveNode::R", "" {
		Properties70:  {
			P: "d|X", "Number", "", "A",0
			P: "d|Y", "Number", "", "A",0
			P: "d|Z", "Number", "", "A",0
		}
	}
	AnimationCurve: 303, "AnimCurve::", "" {
		Default: 0
		KeyVer: 4009
		KeyTime: *2 {
			a: 0,46186158000
		}
		KeyValueFloat: *2 {
			a: 0,90
		}
		KeyAttrFlags: *1 {
			a: 4
		}
		KeyAttrDataFloat: *4 {
			a: 0,0,0,0
		}
		KeyAttrRefCount: *1 {
			a: 2
		}
	}
}
Connections:  {
	C: "OO",200,0
	C: "OO",201,0
	C: "OO",100,200
	C: "OO",100,201
	C: "OO",301,300
	C: "OO",302,301
	C: "OP",302,200, "Lcl Rotation"
	C: "OP",303,302, "d|Z"
}
"#;

#[test]
fn fbx_in_centimetres_with_moving_node() {
    let dir = Dir::new("fbx");
    let made = convert_file(&dir.write("door.fbx", DOOR.as_bytes())).unwrap();
    assert_eq!(made.notes.len(), 1, "{:?}", made.notes);
    let m = read(&made.glb);
    assert_eq!(m.triangle_count(), 2, "форма столкновений не рисуется");
    let (lo, hi) = bounds(&m.parts[0].triangles);
    assert!(lo.abs_diff_eq(Vec3::ZERO, 1e-4), "{lo}");
    assert!(hi.abs_diff_eq(Vec3::new(1.0, 2.0, 0.0), 1e-4), "{hi}");
    // Анимация узла без костей играет в движке.
    let s = m.skeleton.as_ref().unwrap();
    assert_eq!(s.clips.len(), 1);
    assert_eq!(s.clips[0].name, "open");
    assert!((s.clips[0].length - 1.0).abs() < 1e-3);
    let open = pose_part(&m.parts[0], &s.matrices(Some(0), 0.9999)).0;
    let (lo, hi) = bounds(&open);
    assert!((hi.y - 2.0).abs() < 1e-3 && hi.x < 0.01, "{lo} {hi}");
    assert!((lo.z + 1.0).abs() < 1e-3, "дверь открылась: {lo} {hi}");
}

#[test]
fn broken_and_empty_files_are_errors() {
    let dir = Dir::new("broken");
    for (name, data) in [("a.fbx", &b"oops"[..]), ("b.obj", b""), ("c.fbx", b"")] {
        assert!(convert_file(&dir.write(name, data)).is_err(), "{name}");
    }
    assert!(convert_file(&dir.0.join("нет.fbx")).is_err());
}

fn pack(files: &[(&str, &str, &[u8], &str)]) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    let mut add = |name: String, data: &[u8]| {
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        tar.append_data(&mut h, name, data).unwrap();
    };
    for (guid, name, data, meta) in files {
        add(format!("{guid}/asset"), data);
        add(format!("{guid}/asset.meta"), meta.as_bytes());
        add(format!("{guid}/pathname"), name.as_bytes());
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn guid(n: u8) -> String {
    format!("{n:032x}")
}

#[test]
fn unity_pack_gives_models_with_its_materials() {
    let dir = Dir::new("pack");
    let (model, mat, green, script, evil) = (guid(1), guid(2), guid(3), guid(4), guid(5));
    let meta = format!(
        "  externalObjects:\n  - first:\n      type: UnityEngine:Material\n      name: wood\n    second: {{fileID: 2100000, guid: {mat}, type: 2}}\n"
    );
    let text = format!(
        "    m_TexEnvs:\n    - _BaseMap:\n        m_Texture: {{fileID: 2800000, guid: {green}, type: 3}}\n    m_Colors:\n    - _BaseColor: {{r: 1, g: 0.5, b: 1, a: 1}}\n"
    );
    let green_tga = tga([10, 200, 30]);
    let data = pack(&[
        (&model, "Assets/Pack/Стул.obj\n00", OBJ.as_bytes(), &meta),
        (&mat, "Assets/Pack/M_Wood.mat", text.as_bytes(), ""),
        (&green, "Assets/Pack/T_Green.tga", &green_tga, ""),
        (&script, "Assets/Pack/Move.cs", b"class Move {}", ""),
        (&evil, "../../../evil.obj", OBJ.as_bytes(), ""),
    ]);
    let file = dir.write("мебель.unitypackage", &data);
    let out = dir.0.join("out");
    let progress = Arc::new(Progress::default());
    let p = Pack::open(&file, &out, &progress).unwrap();
    assert_eq!(progress.read.load(Ordering::Relaxed), data.len() as u64);
    assert!(!dir.0.join("../../../evil.obj").exists());
    // Лишнего (скрипт) в папке нет, а имена — только номера.
    for entry in std::fs::read_dir(&out).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(!name.starts_with(&script), "{name}");
        assert!(name.as_bytes()[..32].iter().all(u8::is_ascii_hexdigit));
    }
    let k = p
        .models
        .iter()
        .position(|m| m.name == "Assets/Pack/Стул.obj");
    let made = p.convert(k.unwrap()).unwrap();
    assert!(made.notes.is_empty(), "{:?}", made.notes);
    let m = read(&made.glb);
    let wood = m.parts.iter().find(|p| p.material == "wood").unwrap();
    assert!(wood.texture.is_some());
    assert!((wood.color[1] - 0.214).abs() < 0.01, "{:?}", wood.color);
    drop(p);
    assert!(!out.exists(), "временная папка убрана");
}

#[test]
fn bad_packs_leave_nothing_behind() {
    let dir = Dir::new("badpack");
    let progress = Arc::new(Progress::default());
    let out = dir.0.join("out");
    let open = |data: &[u8], progress: &Arc<Progress>| {
        let file: &Path = &dir.write("x.unitypackage", data);
        Pack::open(file, &out, progress).map(|_| ())
    };
    assert!(open(b"oops", &progress).is_err());
    let empty = tar::Builder::new(Vec::new()).into_inner().unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&empty).unwrap();
    assert!(open(&gz.finish().unwrap(), &progress).is_err());
    let good = pack(&[(&guid(1), "Assets/a.obj", OBJ.as_bytes(), "")]);
    assert!(open(&good[..good.len() / 2], &progress).is_err());
    progress.stop.store(true, Ordering::Relaxed);
    assert!(open(&good, &progress).is_err(), "остановили");
    assert!(!out.exists());
}

/// Пак целиком в рабочую папку: модели на своих местах, цветные картинки рядом, битая
/// модель названа, а при остановке папки нет.
#[test]
fn pack_becomes_a_working_folder() {
    let dir = Dir::new("folder");
    let picture = tga([10, 200, 30]);
    let data = pack(&[
        (&guid(1), "Assets/Farm/Models/Cow.obj", OBJ.as_bytes(), ""),
        (
            &guid(2),
            "Assets/Farm/Models/Big/Barn.obj",
            OBJ.as_bytes(),
            "",
        ),
        (&guid(3), "Assets/Farm/Models/Bad.fbx", b"oops", ""),
        (&guid(4), "Assets/Farm/T_Red.tga", &picture, ""),
        (&guid(5), "Assets/Farm/T_Red_Normal.tga", &picture, ""),
    ]);
    let file = dir.write("ферма.unitypackage", &data);
    let progress = Arc::new(Progress::default());
    let p = Pack::open(&file, &dir.0.join("out"), &progress).unwrap();
    let to = dir.0.join("packs").join("ферма");

    let stopped = Unfolding::default();
    stopped.stop.store(true, Ordering::Relaxed);
    assert!(folder::unfold(&p, &file, &to, &stopped).is_err());
    assert!(!to.exists());

    let seen = Unfolding::default();
    folder::unfold(&p, &file, &to, &seen).unwrap();
    assert_eq!(seen.done.load(Ordering::Relaxed), 3);
    let f = Folder::open(&to).unwrap();
    assert_eq!(f.name, "ферма");
    let names = |l: &[folder::Item]| l.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&f.models), ["Big/Barn.glb", "Cow.glb"]);
    assert_eq!(names(&f.pictures), ["T_Red.tga"]);
    assert_eq!(f.skipped.len(), 1);
    assert_eq!(f.skipped[0].0, "Assets/Farm/Models/Bad.fbx");
    assert!(f.models.iter().all(|m| !m.changed));
    assert_eq!(
        read(&std::fs::read(&f.models[1].path).unwrap()).triangle_count(),
        3
    );
    // Готовую папку второй раз не трогаем: в ней могут быть правки.
    assert!(folder::unfold(&p, &file, &to, &seen).is_err());
    let left = std::fs::read_dir(to.parent().unwrap()).unwrap().count();
    assert_eq!(left, 1, "черновика не осталось");
}
