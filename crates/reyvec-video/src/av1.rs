//! Распаковка AV1 через rav1d (перевод dav1d на Rust).
//!
//! rav1d наружу даёт только функции в духе C (`dav1d_open`, `dav1d_send_data`…), поэтому
//! здесь — тонкая обёртка с `unsafe`: весь `unsafe` видео живёт в этом файле. Снаружи —
//! [`Decoder`] без единого указателя: отдал кусок ролика, забрал готовые кадры.
//!
//! Порядок работы dav1d: `send_data` берёт сжатый кусок; если у декодера полно готовых
//! кадров, он отвечает EAGAIN и ждёт, пока их заберут (`get_picture`). `get_picture`
//! отвечает EAGAIN, когда для нового кадра нужно ещё данных.

use std::mem::MaybeUninit;
use std::ptr::NonNull;

use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::include::dav1d::headers::{
    DAV1D_MC_BT470BG, DAV1D_MC_BT601, DAV1D_MC_BT709, DAV1D_MC_IDENTITY, DAV1D_PIXEL_LAYOUT_I400,
    DAV1D_PIXEL_LAYOUT_I420, DAV1D_PIXEL_LAYOUT_I422,
};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_flush,
    dav1d_get_picture, dav1d_open, dav1d_picture_unref, dav1d_send_data,
};

use crate::{Chroma, Matrix, Picture, VideoError};

/// Ответ dav1d «сейчас нельзя: сначала забери кадры / дай ещё данных».
const EAGAIN: i32 = -libc::EAGAIN;

/// Декодер AV1. Один на ролик; не делится между потоками.
pub(crate) struct Decoder {
    ctx: Option<Dav1dContext>,
}

// SAFETY: контекст rav1d рассчитан на работу из любого потока (внутри Arc и свои потоки
// распаковки); мы зовём его только через `&mut self`, то есть не из двух мест сразу.
unsafe impl Send for Decoder {}

impl Decoder {
    /// `threads` = 0 — столько потоков, сколько ядер у процессора.
    pub(crate) fn new(threads: u32) -> Result<Self, VideoError> {
        let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
        // SAFETY: `dav1d_default_settings` пишет все поля настроек, прежнее содержимое не читает.
        let mut settings = unsafe {
            dav1d_default_settings(NonNull::new_unchecked(settings.as_mut_ptr()));
            settings.assume_init()
        };
        settings.n_threads = threads.min(256) as i32;
        let mut ctx: Option<Dav1dContext> = None;
        // SAFETY: оба указателя — на живые локальные переменные нужного типа.
        let r = unsafe {
            dav1d_open(
                Some(NonNull::from(&mut ctx)),
                Some(NonNull::from(&mut settings)),
            )
        };
        if r.0 != 0 || ctx.is_none() {
            return Err(VideoError::Decode(format!(
                "не удалось запустить декодер AV1 (код {})",
                r.0
            )));
        }
        Ok(Self { ctx })
    }

    fn ctx(&self) -> Dav1dContext {
        self.ctx.expect("декодер открыт до Drop")
    }

    /// Отдаёт декодеру сжатый кадр. `timestamp` вернётся у распакованного кадра.
    /// Все готовые за это время кадры складываются в `out`.
    pub(crate) fn push(
        &mut self,
        packet: &[u8],
        timestamp: i64,
        out: &mut Vec<Picture>,
    ) -> Result<(), VideoError> {
        if packet.is_empty() {
            return Ok(());
        }
        let mut data = Dav1dData::default();
        // SAFETY: `data` — живая переменная; после вызова `data.data` указывает на буфер
        // длиной `packet.len()` (или null, если памяти не хватило).
        let buf = unsafe { dav1d_data_create(Some(NonNull::from(&mut data)), packet.len()) };
        if buf.is_null() {
            return Err(VideoError::Decode("нет памяти под сжатый кадр".into()));
        }
        // SAFETY: `buf` — новый буфер ровно на `packet.len()` байт, с `packet` не пересекается.
        unsafe { std::ptr::copy_nonoverlapping(packet.as_ptr(), buf, packet.len()) };
        data.m.timestamp = timestamp;
        let result = loop {
            // SAFETY: контекст открыт; `data` создан `dav1d_data_create`, декодер сдвигает его сам.
            let r = unsafe { dav1d_send_data(Some(self.ctx()), Some(NonNull::from(&mut data))) };
            match r.0 {
                0 => break Ok(()),
                EAGAIN => {
                    // Декодер полон: забираем кадр и пробуем снова. Если кадр ещё в работе у
                    // потоков, первый `get_picture` ответит «пока нет», а второй подряд
                    // дождётся его (так устроен dav1d). Без второго вызова — вечный круг.
                    let got = match self.get_one() {
                        Ok(None) => self.get_one(),
                        other => other,
                    };
                    match got {
                        Ok(Some(p)) => out.push(p),
                        Ok(None) => std::thread::yield_now(),
                        Err(e) => break Err(e),
                    }
                }
                code => {
                    break Err(VideoError::Decode(format!(
                        "испорченный кадр AV1 (код {code})"
                    )));
                }
            }
        };
        if data.sz > 0 {
            // SAFETY: `data` всё ещё держит буфер; отпускаем его, раз декодер его не взял.
            unsafe { dav1d_data_unref(Some(NonNull::from(&mut data))) };
        }
        result?;
        // Один вопрос без ожидания: готов кадр — берём, нет — потоки работают дальше,
        // пока мы читаем следующий кусок файла.
        if let Some(p) = self.get_one()? {
            out.push(p);
        }
        Ok(())
    }

    /// Один вызов `get_picture`: кадр, `None` («пока нет») или ошибка. Второй вызов подряд
    /// без новых данных ждёт потоки распаковки.
    fn get_one(&mut self) -> Result<Option<Picture>, VideoError> {
        let mut pic = Dav1dPicture::default();
        // SAFETY: контекст открыт; `pic` — живая переменная, декодер пишет в неё кадр.
        let r = unsafe { dav1d_get_picture(Some(self.ctx()), Some(NonNull::from(&mut pic))) };
        match r.0 {
            0 => {
                let picture = copy_picture(&pic);
                // SAFETY: `pic` выдан `dav1d_get_picture` и больше не нужен.
                unsafe { dav1d_picture_unref(Some(NonNull::from(&mut pic))) };
                picture.map(Some)
            }
            EAGAIN => Ok(None),
            code => Err(VideoError::Decode(format!(
                "кадр AV1 не распаковался (код {code})"
            ))),
        }
    }

    /// Конец ролика: дожидается и забирает кадры, которые ещё распаковываются.
    pub(crate) fn finish(&mut self, out: &mut Vec<Picture>) -> Result<(), VideoError> {
        // Первый пустой ответ значит «пока нет», второй подряд — «больше не будет».
        let mut empty = 0;
        while empty < 2 {
            match self.get_one()? {
                Some(p) => {
                    out.push(p);
                    empty = 0;
                }
                None => empty += 1,
            }
        }
        Ok(())
    }

    /// Забывает всё начатое: после перемотки ролик идёт с нового места.
    pub(crate) fn flush(&mut self) {
        // SAFETY: контекст открыт и не закрыт.
        unsafe { dav1d_flush(self.ctx()) };
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        if self.ctx.is_some() {
            // SAFETY: контекст из `dav1d_open`; `dav1d_close` закрывает его и пишет `None`.
            unsafe { dav1d_close(Some(NonNull::from(&mut self.ctx))) };
        }
    }
}

/// Копирует плоскости кадра dav1d в свои массивы (8 бит; 10 и 12 бит сжимаются до 8).
fn copy_picture(pic: &Dav1dPicture) -> Result<Picture, VideoError> {
    let width = pic.p.w.max(0) as u32;
    let height = pic.p.h.max(0) as u32;
    let bpc = pic.p.bpc;
    let chroma = match pic.p.layout {
        DAV1D_PIXEL_LAYOUT_I400 => Chroma::Gray,
        DAV1D_PIXEL_LAYOUT_I420 => Chroma::Yuv420,
        DAV1D_PIXEL_LAYOUT_I422 => Chroma::Yuv422,
        _ => Chroma::Yuv444,
    };
    let (mut matrix, mut full_range) = (Matrix::Unknown, false);
    if let Some(seq) = pic.seq_hdr {
        // SAFETY: заголовок последовательности живёт, пока живёт кадр (`pic` ещё не отпущен).
        let seq = unsafe { seq.as_ref() };
        full_range = seq.color_range != 0;
        matrix = match seq.mtrx {
            DAV1D_MC_BT709 => Matrix::Bt709,
            DAV1D_MC_BT601 | DAV1D_MC_BT470BG => Matrix::Bt601,
            DAV1D_MC_IDENTITY => Matrix::Identity,
            _ => Matrix::Unknown,
        };
    }
    let (cw, ch) = chroma.plane_size(width, height);
    let wide = bpc > 8;
    let shift = (bpc - 8).max(0) as u32;
    let plane = |i: usize, stride: isize, w: u32, h: u32| -> Vec<u8> {
        let mut out = Vec::with_capacity((w * h) as usize);
        let Some(base) = pic.data[i] else {
            return out;
        };
        for row in 0..h as isize {
            // SAFETY: dav1d выдаёт плоскость высотой `h` строк с шагом `stride` байт, в строке
            // не меньше `w` точек (по 1 байту при 8 битах и по 2 при 10–12 битах).
            unsafe {
                let line = base.as_ptr().cast::<u8>().offset(row * stride);
                if wide {
                    let line = std::slice::from_raw_parts(line.cast::<u16>(), w as usize);
                    out.extend(line.iter().map(|&v| (v >> shift).min(255) as u8));
                } else {
                    out.extend_from_slice(std::slice::from_raw_parts(line, w as usize));
                }
            }
        }
        out
    };
    let y = plane(0, pic.stride[0], width, height);
    let (u, v) = if chroma == Chroma::Gray {
        (Vec::new(), Vec::new())
    } else {
        (
            plane(1, pic.stride[1], cw, ch),
            plane(2, pic.stride[1], cw, ch),
        )
    };
    if y.len() != (width * height) as usize {
        return Err(VideoError::Decode("декодер отдал кадр без яркости".into()));
    }
    Ok(Picture {
        time: 0.0,
        timestamp: pic.m.timestamp,
        width,
        height,
        chroma,
        matrix,
        full_range,
        bit_depth: bpc.max(0) as u8,
        y,
        u,
        v,
    })
}
