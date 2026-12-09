//! Ролики в интерфейсе (Вд.2б): блоки `.background(video("videos/intro.webm", loop: true))`.
//!
//! Экран (`reyvec-ui`) только знает, где ролики, и не читает их. Здесь на каждый путь
//! держится проигрыватель (`reyvec_video::Player`, свой поток распаковки); каждый кадр
//! экрана его часы двигаются, и новый кадр ролика кладётся в экран через
//! `UiScreen::set_video_frame` — без новой раскладки экрана. Видеокарта по постоянному
//! номеру потока (`UiImage::stream`) заливает кадр в ту же текстуру.
//!
//! Пока экран не рисуется (страница спрятана), часы его роликов стоят.

use std::collections::HashMap;
use std::path::Path;

use reyvec_ui::UiScreen;
use reyvec_ui::image::UiImage;
use reyvec_video::{Player, PlayerOptions};

/// Проигрыватели роликов одного экрана.
#[derive(Default)]
pub(crate) struct UiVideos {
    /// По пути из файла экрана; `None` — ролик не открылся (ошибка уже в логе).
    players: HashMap<String, Option<Player>>,
    /// Номер сборки экрана, по которому список роликов сверялся в последний раз.
    generation: Option<u64>,
}

impl UiVideos {
    /// Двигает часы роликов экрана на `dt` и кладёт в экран новые кадры. `dir` — папка
    /// `ui/`: пути роликов от неё, как у картинок.
    pub(crate) fn sync(&mut self, screen: &mut UiScreen, dir: &Path, dt: f64) {
        // Экран пересобран или новый: кадры роликов в нём надо положить заново.
        let rebuilt = self.generation != Some(screen.generation());
        if rebuilt {
            self.generation = Some(screen.generation());
            let wanted = screen.videos();
            // Ролики, которых больше нет в файле, закрываются (их поток останавливается).
            self.players.retain(|path, p| {
                wanted.iter().any(|(w, v)| {
                    w == path && p.as_ref().is_none_or(|p| p.options().looping == v.looped)
                })
            });
            for (path, video) in wanted {
                if self.players.contains_key(&path) {
                    continue;
                }
                let file = reyvec_files::path_of(Some(dir), &path);
                let options = PlayerOptions {
                    looping: video.looped,
                    autoplay: true,
                };
                let player = match Player::open(&file, options) {
                    Ok(p) => {
                        let i = p.info();
                        tracing::info!(
                            "интерфейс: ролик {path}: {}×{}, {:.1} с",
                            i.width,
                            i.height,
                            i.duration
                        );
                        Some(p)
                    }
                    Err(e) => {
                        tracing::warn!("интерфейс: ролик {path}: {e}");
                        None
                    }
                };
                self.players.insert(path, player);
            }
        }
        for (path, player) in &mut self.players {
            let Some(player) = player else { continue };
            let fresh = player.advance(dt);
            if !fresh && !rebuilt {
                continue;
            }
            if let Some(f) = player.frame() {
                // Копия точек: экран и видеокарта держат свою. Уйдёт с переводом цвета
                // шейдером (Вд.4), когда кадр будет плоскостями YUV.
                let img = UiImage::new(f.width, f.height, f.rgba.clone());
                screen.set_video_frame(path, img);
            }
        }
    }

    /// Экран заменён новым (перечитан из файла): при следующем `sync` кадры кладутся
    /// заново, проигрыватели остаются.
    pub(crate) fn screen_replaced(&mut self) {
        self.generation = None;
    }

    /// Сколько роликов открыто (для проверок).
    #[cfg(test)]
    pub(crate) fn open_count(&self) -> usize {
        self.players.values().filter(|p| p.is_some()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Экран с роликом из папки: кадр приходит в список рисования, по ходу часов меняется,
    /// а раскладка экрана при этом не пересобирается.
    #[test]
    fn screen_gets_frames_of_its_video() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-video-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("videos")).unwrap();
        let clip =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../reyvec-video/tests/data/kraski.webm");
        std::fs::copy(clip, dir.join("videos/k.webm")).unwrap();
        std::fs::write(
            dir.join("t.rui"),
            r#"screen T { Rect().size(96, 64).background(video("videos/k.webm", loop: true)) }"#,
        )
        .unwrap();
        let mut screen = UiScreen::load(&dir, "t.rui").expect("экран с роликом");
        let mut videos = UiVideos::default();
        let frame_key = |screen: &mut UiScreen| {
            let draw = screen.draw([1920.0, 1080.0]);
            let img = draw
                .images
                .iter()
                .find(|i| i.stream.is_some())
                .expect("кадр ролика в рисунке");
            (img.key, img.pixels[..3].to_vec())
        };
        // Первый кадр: ждём, пока поток его распакует.
        let mut first = None;
        for _ in 0..500 {
            videos.sync(&mut screen, &dir, 0.0);
            if screen
                .draw([1920.0, 1080.0])
                .images
                .iter()
                .any(|i| i.stream.is_some())
            {
                first = Some(frame_key(&mut screen));
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (key0, red) = first.expect("первый кадр пришёл");
        assert_eq!(videos.open_count(), 1);
        assert!(
            red[0] > 240 && red[1] < 15,
            "первая секунда красная: {red:?}"
        );
        let generation = screen.generation();
        // Полторы секунды по 1/60: кадр меняется, раскладка — нет.
        for _ in 0..90 {
            videos.sync(&mut screen, &dir, 1.0 / 60.0);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let (key1, green) = frame_key(&mut screen);
        assert_ne!(key0, key1, "кадр сменился");
        assert!(
            green[1] > 240 && green[0] < 15,
            "на 1,5 с зелёный: {green:?}"
        );
        assert_eq!(screen.generation(), generation, "экран не пересобирался");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
