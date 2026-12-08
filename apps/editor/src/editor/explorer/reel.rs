//! Просмотр ролика по пробелу (Вд.5): кадры распаковывает свой поток (`reyvec_app::video`)
//! чуть наперёд, окно показывает тот, чьё время пришло. Внизу — «играть / пауза», время и
//! бегунок: перетащил — поток прыгает к этому месту и показывает кадр там.
//! Звука у роликов пока нет (Вд.3 движка).

use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::time::Instant;

use super::*;

/// Сколько кадров поток держит наперёд.
const AHEAD: usize = 3;

/// Просьба к потоку: прыгнуть к секунде (номер поколения — чтобы забыть старые кадры).
struct Seek(f64, u64);

/// Кадр из потока: поколение, время, картинка.
type Shot = (u64, f64, egui::ColorImage);

/// Ролик, открытый в просмотре.
pub(super) struct Reel {
    pub(super) path: PathBuf,
    duration: f64,
    error: Option<String>,
    seek: Option<Sender<Seek>>,
    shots: Option<Receiver<Shot>>,
    /// Поколение: растёт с каждым прыжком.
    generation: u64,
    /// Следующий готовый кадр, если его время ещё не пришло.
    next: Option<(f64, egui::ColorImage)>,
    shown: Option<(f64, egui::TextureHandle)>,
    /// Часы: время ролика на момент `since` и идут ли они.
    at: f64,
    since: Instant,
    playing: bool,
    /// Ждём первый кадр после прыжка (показать его даже на паузе).
    want_first: bool,
}

impl Reel {
    pub(super) fn open(path: &Path) -> Self {
        let mut reel = Reel {
            path: path.to_path_buf(),
            duration: 0.0,
            error: None,
            seek: None,
            shots: None,
            generation: 0,
            next: None,
            shown: None,
            at: 0.0,
            since: Instant::now(),
            playing: true,
            want_first: true,
        };
        let video = match reyvec_app::video::Video::open(path) {
            Ok(v) => v,
            Err(e) => {
                reel.error = Some(e.to_string());
                return reel;
            }
        };
        reel.duration = video.info().duration;
        let (seek_tx, seek_rx) = channel();
        let (shot_tx, shot_rx) = sync_channel(AHEAD);
        let spawned = std::thread::Builder::new()
            .name("ролик".into())
            .spawn(move || decode(video, seek_rx, shot_tx));
        match spawned {
            Ok(_) => {
                reel.seek = Some(seek_tx);
                reel.shots = Some(shot_rx);
            }
            Err(e) => reel.error = Some(e.to_string()),
        }
        reel
    }

    /// Время ролика сейчас.
    fn clock(&self) -> f64 {
        if self.playing {
            self.at + self.since.elapsed().as_secs_f64()
        } else {
            self.at
        }
    }

    fn set_playing(&mut self, on: bool) {
        self.at = self.clock();
        self.since = Instant::now();
        self.playing = on;
    }

    fn jump(&mut self, t: f64) {
        let t = t.clamp(0.0, self.duration.max(0.0));
        self.generation += 1;
        self.next = None;
        self.want_first = true;
        self.at = t;
        self.since = Instant::now();
        if let Some(tx) = &self.seek {
            let _ = tx.send(Seek(t, self.generation));
        }
    }

    /// Забрать кадры, чьё время пришло, и показать последний.
    fn pump(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.shots else {
            return;
        };
        loop {
            if self.next.is_none() {
                match rx.try_recv() {
                    Ok((g, t, img)) if g == self.generation => self.next = Some((t, img)),
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            let Some((t, _)) = &self.next else {
                break;
            };
            let t = *t;
            if !(self.want_first || t <= self.clock()) {
                break;
            }
            let (t, img) = self.next.take().unwrap_or((t, egui::ColorImage::default()));
            if self.want_first {
                // После прыжка часы встают на время найденного кадра.
                self.want_first = false;
                self.at = t;
                self.since = Instant::now();
            }
            match &mut self.shown {
                Some((st, tex)) => {
                    tex.set(img, egui::TextureOptions::LINEAR);
                    *st = t;
                }
                None => {
                    let tex = ctx.load_texture(
                        format!("ролик:{}", self.path.display()),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.shown = Some((t, tex));
                }
            }
        }
        if self.playing && self.clock() >= self.duration && self.duration > 0.0 {
            // Конец: стоп на последнем кадре, «играть» начнёт сначала.
            self.at = self.duration;
            self.playing = false;
        }
    }

    /// Нарисовать ролик и полосу управления в `area`.
    pub(super) fn ui(&mut self, ui: &mut Ui, area: Rect) {
        if let Some(e) = &self.error {
            let e = e.clone();
            ui.allocate_rect(area, Sense::hover());
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                e,
                egui::FontId::proportional(FONT_BODY),
                BAD,
            );
            return;
        }
        self.pump(ui.ctx());
        let bar = 34.0;
        let pic = Rect::from_min_max(area.min, pos2(area.max.x, area.max.y - bar - GAP_S));
        match &self.shown {
            Some((_, tex)) => {
                let s = tex.size();
                let (w, h) = (s[0] as f32, s[1] as f32);
                let k = (pic.width() / w).min(pic.height() / h);
                let r = Rect::from_center_size(pic.center(), vec2(w * k, h * k));
                ui.painter().image(
                    tex.id(),
                    r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                ui.painter().text(
                    pic.center(),
                    Align2::CENTER_CENTER,
                    "Ролик открывается…",
                    egui::FontId::proportional(FONT_BODY),
                    MUTED,
                );
            }
        }
        let bar_rect = Rect::from_min_max(pos2(area.min.x, area.max.y - bar), area.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar_rect));
        child.horizontal_centered(|ui| {
            let label = if self.playing {
                "Пауза"
            } else {
                "Играть"
            };
            if ui.button(label).clicked() {
                if !self.playing && self.clock() >= self.duration - 0.01 {
                    self.jump(0.0);
                }
                let on = !self.playing;
                self.set_playing(on);
            }
            let now = self.clock().min(self.duration);
            ui.label(
                RichText::new(format!("{} / {}", clock(now), clock(self.duration))).color(MUTED),
            );
            let mut t = now as f32;
            ui.spacing_mut().slider_width = (ui.available_width() - GAP_S).max(60.0);
            let r = ui.add(
                egui::Slider::new(&mut t, 0.0..=self.duration.max(0.01) as f32).show_value(false),
            );
            if r.changed() {
                self.jump(f64::from(t));
            }
        });
        ui.allocate_rect(area, Sense::hover());
        if self.playing || self.want_first {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(10));
        }
    }
}

/// «1:05» из секунд.
fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Поток распаковки: кадры по порядку, по просьбе — прыжок. Кончается, когда окно закрыли.
fn decode(mut video: reyvec_app::video::Video, seek: Receiver<Seek>, out: SyncSender<Shot>) {
    let mut generation = 0;
    let mut ended = false;
    loop {
        // В конце ролика ждём только прыжка.
        let ask = if ended {
            match seek.recv() {
                Ok(s) => Some(s),
                Err(_) => return,
            }
        } else {
            seek.try_recv().ok()
        };
        if let Some(Seek(t, g)) = ask {
            generation = g;
            ended = false;
            if video.seek(t).is_err() {
                ended = true;
                continue;
            }
        }
        match video.next_frame() {
            Ok(Some(p)) => {
                let img = egui::ColorImage::from_rgba_unmultiplied(
                    [p.width as usize, p.height as usize],
                    &p.to_rgba(),
                );
                if out.send((generation, p.time, img)).is_err() {
                    return;
                }
            }
            Ok(None) | Err(_) => ended = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Поток отдаёт кадры по порядку, а после прыжка — кадры нового поколения с того места.
    #[test]
    fn reel_thread_plays_and_jumps() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/video/proba-1080.webm");
        let video = reyvec_app::video::Video::open(&path).unwrap();
        let duration = video.info().duration;
        let (seek_tx, seek_rx) = channel();
        let (shot_tx, shot_rx) = sync_channel(AHEAD);
        let worker = std::thread::spawn(move || decode(video, seek_rx, shot_tx));
        let (g, t0, img) = shot_rx.recv().unwrap();
        assert_eq!(g, 0);
        assert!(img.size[0] > 0);
        let (_, t1, _) = shot_rx.recv().unwrap();
        assert!(t1 > t0, "{t0} → {t1}");
        seek_tx.send(Seek(duration * 0.5, 1)).unwrap();
        let fresh = loop {
            let (g, t, _) = shot_rx.recv().unwrap();
            if g == 1 {
                break t;
            }
        };
        assert!(
            (fresh - duration * 0.5).abs() < 0.1,
            "{fresh} из {duration}"
        );
        drop(shot_rx);
        drop(seek_tx);
        worker.join().unwrap();
    }
}
