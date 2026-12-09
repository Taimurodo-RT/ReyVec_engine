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
fn centre(rgba: &[u8], width: u32, height: u32) -> [u8; 3] {
    let i = ((height / 2 * width + width / 2) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

#[derive(Debug, PartialEq)]
enum Colour {
    Red,
    Green,
    Blue,
}

fn colour(p: &Picture) -> Colour {
    colour_of(&p.to_rgba(), p.width, p.height, p.time)
}

fn colour_of(rgba: &[u8], width: u32, height: u32, time: f64) -> Colour {
    let [r, g, b] = centre(rgba, width, height);
    let near = |v: u8, want: u8| v.abs_diff(want) <= 12;
    if near(r, 255) && near(g, 0) && near(b, 0) {
        Colour::Red
    } else if near(r, 0) && near(g, 255) && near(b, 0) {
        Colour::Green
    } else if near(r, 0) && near(g, 0) && near(b, 255) {
        Colour::Blue
    } else {
        panic!("кадр {time:.2} с — непонятный цвет {:?}", [r, g, b]);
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

// ---- Проигрыватель (Вд.2) ----

use reyvec_video::{Player, PlayerOptions};

/// Цвет середины кадра проигрывателя.
fn frame_colour(f: &reyvec_video::Frame) -> Colour {
    colour_of(&f.rgba, f.width, f.height, f.time)
}

/// Двигает часы шагами по 1/60 с, пока не пройдёт `seconds`, каждый раз давая потоку
/// время положить кадры (в игре между кадрами проходит 16 мс).
fn run(player: &mut Player, seconds: f64) {
    let steps = (seconds * 60.0).round() as usize;
    for _ in 0..steps {
        player.wait_ready();
        player.advance(1.0 / 60.0);
    }
    player.wait_ready();
}

#[test]
fn player_shows_frame_for_clock() {
    let mut player = Player::open(data("kraski.webm"), PlayerOptions::default()).unwrap();
    player.wait_ready();
    let first = player.frame().expect("первый кадр сразу").clone();
    assert_eq!(first.time, 0.0);
    assert_eq!(frame_colour(&first), Colour::Red);
    run(&mut player, 1.5);
    let f = player.frame().unwrap();
    assert!((f.time - 1.5).abs() < 0.11, "часы 1.5 с, кадр {}", f.time);
    assert_eq!(frame_colour(f), Colour::Green);
    assert!(player.playing());
    // До конца: встаёт на последнем кадре.
    run(&mut player, 2.0);
    assert!(player.ended());
    assert!((player.frame().unwrap().time - 2.9).abs() < 0.001);
    assert_eq!(player.time(), 3.0);
    // «Играть» после конца — с начала.
    player.play();
    run(&mut player, 0.2);
    assert!(
        player.frame().unwrap().time < 0.25,
        "{}",
        player.frame().unwrap().time
    );
}

#[test]
fn player_loops_without_gap() {
    let options = PlayerOptions {
        looping: true,
        autoplay: true,
    };
    let mut player = Player::open(data("kraski.mp4"), options).unwrap();
    let mut times = Vec::new();
    let mut last = 0;
    for _ in 0..(7 * 60) {
        player.wait_ready();
        player.advance(1.0 / 60.0);
        if player.serial() != last {
            last = player.serial();
            times.push(player.frame().unwrap().at);
        }
    }
    assert!(!player.ended());
    // Кадры идут подряд через 0,1 с и на стыке кругов (3,0 → 3,0 → …).
    for w in times.windows(2) {
        assert!(
            (w[1] - w[0] - 0.1).abs() < 0.002,
            "скачок {:.3} → {:.3}",
            w[0],
            w[1]
        );
    }
    assert!(times.len() >= 69, "за 7 с {} кадров", times.len());
    assert!(
        (player.time() - 1.0).abs() < 0.02,
        "по кругу 7 с = 1 с, а {}",
        player.time()
    );
}

#[test]
fn player_pause_and_seek() {
    let options = PlayerOptions {
        looping: false,
        autoplay: false,
    };
    let mut player = Player::open(data("kraski.webm"), options).unwrap();
    run(&mut player, 1.0);
    // Без autoplay часы стоят на первом кадре.
    assert_eq!(player.frame().unwrap().time, 0.0);
    assert!(!player.playing());
    player.seek(2.5);
    player.wait_ready();
    let f = player.frame().unwrap();
    assert!((f.time - 2.5).abs() < 0.001, "{}", f.time);
    assert_eq!(frame_colour(f), Colour::Blue);
    player.play();
    run(&mut player, 0.3);
    assert!((player.frame().unwrap().time - 2.8).abs() < 0.11);
    player.pause();
    let t = player.time();
    run(&mut player, 0.5);
    assert_eq!(player.time(), t);
}

#[test]
fn player_reports_bad_file_at_once() {
    assert!(Player::open(data("h264.mp4"), PlayerOptions::default()).is_err());
}
