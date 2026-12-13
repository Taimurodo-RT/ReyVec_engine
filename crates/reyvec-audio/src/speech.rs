//! Озвучка текста для незрячих (ТК.10): голос системы читает то, что просит интерфейс.
//!
//! На Windows — голос SAPI (`ISpVoice`, есть в каждой Windows, русский голос ставится
//! вместе с русским языком системы). Голос живёт в своём потоке: COM там свой, а игре
//! достаётся только очередь строк. Новая строка перебивает недочитанную — так звучит
//! любая экранная читалка: навели на другую кнопку, и читается уже она. Весь `unsafe`
//! озвучки — в этом файле. На других системах голоса пока нет: строки уходят в журнал.

use std::sync::mpsc::{Sender, channel};

/// Голос системы.
pub struct Speech {
    tx: Option<Sender<String>>,
}

impl Speech {
    /// Голос заводится при первой строке, а не здесь: без озвучки поток не нужен.
    pub fn new() -> Self {
        Self { tx: None }
    }

    /// Прочитать `text` вслух, перебив то, что читается сейчас.
    pub fn say(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        tracing::info!("озвучка: {text}");
        let tx = self.tx.get_or_insert_with(start);
        if tx.send(text.to_owned()).is_err() {
            // Поток голоса упал — следующая строка заведёт его заново.
            self.tx = None;
        }
    }

    /// Замолчать (озвучку выключили).
    pub fn stop(&mut self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(String::new());
        }
    }
}

impl Default for Speech {
    fn default() -> Self {
        Self::new()
    }
}

fn start() -> Sender<String> {
    let (tx, rx) = channel::<String>();
    let spawned = std::thread::Builder::new()
        .name("reyvec-speech".into())
        .spawn(move || {
            let voice = win::Voice::new();
            if voice.is_none() {
                tracing::warn!("озвучка: голоса системы нет, строки только в журнал");
            }
            for text in rx {
                if let Some(v) = &voice {
                    v.say(&text);
                }
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("озвучка: поток голоса не запустился: {e}");
    }
    tx
}

#[cfg(windows)]
mod win {
    use windows::Win32::Media::Speech::{
        ISpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SpVoice,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::core::HSTRING;

    pub(super) struct Voice(ISpVoice);

    impl Voice {
        pub(super) fn new() -> Option<Voice> {
            // SAFETY: поток голоса свой, COM в нём заводится один раз и до конца потока;
            // голос создаётся и используется только в этом потоке.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                CoCreateInstance::<_, ISpVoice>(&SpVoice, None, CLSCTX_ALL)
                    .ok()
                    .map(Voice)
            }
        }

        /// Пустая строка с «перебить» просто глушит голос.
        pub(super) fn say(&self, text: &str) {
            let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;
            let wide = HSTRING::from(text);
            // SAFETY: строка живёт до конца вызова, SAPI копирует её для чтения в фоне.
            if let Err(e) = unsafe { self.0.Speak(&wide, flags, None) } {
                tracing::warn!("озвучка: {e}");
            }
        }
    }
}

#[cfg(not(windows))]
mod win {
    pub(super) struct Voice;

    impl Voice {
        pub(super) fn new() -> Option<Voice> {
            None
        }

        pub(super) fn say(&self, _text: &str) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Без голоса системы (Linux, CI) строки не теряют игру: ничего не падает.
    #[test]
    fn speech_without_a_voice_is_quiet() {
        let mut s = Speech::new();
        s.say("  ");
        assert!(s.tx.is_none(), "пустое не заводит голос");
        s.say("Играть");
        s.stop();
        s.say("Настройки");
        assert!(s.tx.is_some());
    }
}
