//! Ролики из `tests/data`: `kraski.webm` и `kraski.mp4` — одно и то же, 96×64, 10 кадров в
//! секунду, 3 секунды: секунда красного, секунда зелёного, секунда синего, ключевой кадр
//! каждую секунду. Сделаны так:
//!
//! ```text
//! ffmpeg -f lavfi -i "color=c=red:s=96x64:r=10:d=1[a];color=c=lime:s=96x64:r=10:d=1[b];
//!   color=c=blue:s=96x64:r=10:d=1[c];[a][b][c]concat=n=3:v=1:a=0" -c:v libaom-av1
//!   -cpu-used 8 -g 10 -crf 30 -pix_fmt yuv420p kraski.webm
//! ffmpeg -i kraski.webm -c copy kraski.mp4
//! ```
//!
//! `h264.mp4` — серый кадр 16×16 в H.264: движок должен честно сказать, что это не AV1.

use std::path::PathBuf;

use reyvec_video::{Container, Picture, Video, VideoError};

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// Цвет точки в середине кадра.
fn centre(p: &Picture) -> [u8; 3] {
    let rgba = p.to_rgba();
    let i = ((p.height / 2 * p.width + p.width / 2) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

#[derive(Debug, PartialEq)]
enum Colour {
    Red,
    Green,
    Blue,
}

fn colour(p: &Picture) -> Colour {
    let [r, g, b] = centre(p);
    let near = |v: u8, want: u8| v.abs_diff(want) <= 12;
    if near(r, 255) && near(g, 0) && near(b, 0) {
        Colour::Red
    } else if near(r, 0) && near(g, 255) && near(b, 0) {
        Colour::Green
    } else if near(r, 0) && near(g, 0) && near(b, 255) {
        Colour::Blue
    } else {
        panic!("кадр {:.2} с — непонятный цвет {:?}", p.time, [r, g, b]);
    }
}

fn expected(time: f64) -> Colour {
    match time {
        t if t < 0.95 => Colour::Red,
        t if t < 1.95 => Colour::Green,
        _ => Colour::Blue,
    }
}

#[test]
fn info_of_both_containers() {
    for (name, container) in [
        ("kraski.webm", Container::Webm),
        ("kraski.mp4", Container::Mp4),
    ] {
        let video = Video::open(data(name)).unwrap();
        let info = video.info();
        assert_eq!((info.width, info.height), (96, 64), "{name}");
        assert_eq!(info.frames, 30, "{name}");
        assert!((info.fps - 10.0).abs() < 0.01, "{name}: {} к/с", info.fps);
        assert!(
            (info.duration - 3.0).abs() < 0.01,
            "{name}: {} с",
            info.duration
        );
        assert!(info.keyframes >= 3, "{name}: ключевых {}", info.keyframes);
        assert_eq!(info.container, container);
    }
}

#[test]
fn every_frame_in_order_with_right_colour() {
    for name in ["kraski.webm", "kraski.mp4"] {
        let mut video = Video::open(data(name)).unwrap();
        let mut times = Vec::new();
        while let Some(p) = video.next_frame().unwrap() {
            assert_eq!((p.width, p.height, p.bit_depth), (96, 64, 8));
            assert_eq!(p.y.len(), 96 * 64);
            assert_eq!(p.u.len(), 48 * 32);
            assert_eq!(colour(&p), expected(p.time), "{name}: кадр {:.2} с", p.time);
            times.push(p.time);
        }
        assert_eq!(times.len(), 30, "{name}");
        for (i, t) in times.iter().enumerate() {
            assert!(
                (t - i as f64 * 0.1).abs() < 0.002,
                "{name}: кадр {i} в {t} с"
            );
        }
        // Конец ролика — это конец, и повторный вопрос его не ломает.
        assert!(video.next_frame().unwrap().is_none());
    }
}

#[test]
fn seek_lands_on_asked_time() {
    for name in ["kraski.webm", "kraski.mp4"] {
        let mut video = Video::open(data(name)).unwrap();
        for (to, colour_there) in [
            (1.5, Colour::Green),
            (0.2, Colour::Red),
            (2.7, Colour::Blue),
            (1.0, Colour::Green),
        ] {
            video.seek(to).unwrap();
            let p = video.next_frame().unwrap().unwrap();
            assert!(
                (p.time - to).abs() < 0.051,
                "{name}: просили {to} с, пришёл {} с",
                p.time
            );
            assert_eq!(
                colour(&p),
                colour_there,
                "{name}: после перемотки на {to} с"
            );
        }
        // Дальше перемотки ролик идёт подряд.
        let next = video.next_frame().unwrap().unwrap();
        assert!((next.time - 1.1).abs() < 0.002, "{name}: {}", next.time);
        // За конец — кадров нет; с начала — снова первый.
        video.seek(99.0).unwrap();
        assert!(video.next_frame().unwrap().is_none(), "{name}");
        video.seek(0.0).unwrap();
        assert_eq!(video.next_frame().unwrap().unwrap().time, 0.0, "{name}");
    }
}

#[test]
fn one_thread_gives_same_frames() {
    let mut many = Video::open(data("kraski.webm")).unwrap();
    let mut one = Video::open_with_threads(data("kraski.webm"), 1).unwrap();
    loop {
        match (many.next_frame().unwrap(), one.next_frame().unwrap()) {
            (Some(a), Some(b)) => assert!(a == b, "кадр {:.2} с отличается", a.time),
            (None, None) => break,
            (a, b) => panic!(
                "разное число кадров: {:?} / {:?}",
                a.map(|p| p.time),
                b.map(|p| p.time)
            ),
        }
    }
}

#[test]
fn clear_errors() {
    let Err(e) = Video::open(data("h264.mp4")) else {
        panic!("H.264 не должен открываться")
    };
    assert_eq!(e, VideoError::Codec("H.264".into()));
    assert!(e.to_string().contains("только AV1"), "{e}");

    let Err(e) = Video::open(data("нет-такого.webm")) else {
        panic!("файла нет")
    };
    assert!(matches!(e, VideoError::Io(_)), "{e:?}");

    let Err(e) = Video::open(data("../video.rs")) else {
        panic!(".rs — не ролик")
    };
    assert!(matches!(e, VideoError::Format(_)), "{e:?}");
    assert!(reyvec_video::is_video_file(&data("kraski.WEBM")));
    assert!(!reyvec_video::is_video_file(&data("kraski.ogg")));
}

/// Пример из песочницы: 1080p, 4 с, ключевые кадры в 0 и 2 с, у ffmpeg несколько кластеров
/// с оглавлением (Cues). Своя перемотка matroska-demuxer сюда попадала мимо — «конец файла».
#[test]
fn seek_into_later_cluster_of_big_example() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/video/proba-1080.webm");
    let mut video = Video::open(path).unwrap();
    assert_eq!(
        (video.info().width, video.info().height, video.info().frames),
        (1920, 1080, 120)
    );
    assert!(
        (video.info().fps - 30.0).abs() < 0.01,
        "{}",
        video.info().fps
    );
    for to in [2.5, 2.0, 0.5, 3.9] {
        video.seek(to).unwrap();
        let p = video
            .next_frame()
            .unwrap()
            .unwrap_or_else(|| panic!("после перемотки на {to} с нет кадра"));
        assert!(
            (p.time - to).abs() < 0.02,
            "просили {to} с, пришёл {} с",
            p.time
        );
    }
}
