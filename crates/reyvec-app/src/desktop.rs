//! Окно сценария — на другом рабочем столе Windows (Win+Tab), чтобы проверки не всплывали
//! перед человеком. Номер стола — в переменной `REYVEC_DESKTOP` (с 1, как в Win+Tab);
//! без неё окно открывается, где обычно.
//!
//! Свой открытый интерфейс Windows для столов умеет одно: перенести окно своей программы.
//! Создать стол или перейти на него он не даёт, а список столов лежит в реестре
//! проводника. Не вышло — окно остаётся на месте, а в журнале видно почему.

use winit::window::Window;

/// Номер стола из `REYVEC_DESKTOP`; `None` — переносить не просили.
fn asked() -> Option<usize> {
    std::env::var("REYVEC_DESKTOP").ok()?.trim().parse().ok()
}

/// Перенести окно сценария на стол из `REYVEC_DESKTOP`.
pub fn send_away(window: &Window) {
    let Some(n) = asked() else { return };
    match imp::send(window, n) {
        Ok(()) => tracing::info!("Окно на рабочем столе {n}"),
        Err(e) => tracing::warn!("Окно осталось на этом рабочем столе: {e}"),
    }
}

/// Стол номер `n` (с 1) из списка проводника: по 16 байт на стол.
#[cfg(any(windows, test))]
fn pick(list: &[u8], n: usize) -> Result<[u8; 16], String> {
    let (all, _) = list.as_chunks::<16>();
    n.checked_sub(1)
        .and_then(|i| all.get(i))
        .copied()
        .ok_or(format!(
            "стола {n} нет, всего их {} (новый: Win+Ctrl+D)",
            all.len().max(1)
        ))
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
    use windows::core::{GUID, w};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::Window;

    /// Список столов проводника.
    fn list() -> Result<Vec<u8>, String> {
        let mut buf = vec![0u8; 16 * 64];
        let mut size = buf.len() as u32;
        // SAFETY: буфер жив до конца вызова, `size` — его длина в байтах.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops"),
                w!("VirtualDesktopIDs"),
                RRF_RT_REG_BINARY,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        code.ok()
            .map_err(|e| format!("список столов не прочитать: {e}"))?;
        buf.truncate(size as usize);
        Ok(buf)
    }

    pub(super) fn send(window: &Window, n: usize) -> Result<(), String> {
        let id = super::pick(&list()?, n)?;
        let part = |a: usize| [id[a], id[a + 1]];
        let guid = GUID {
            data1: u32::from_le_bytes([id[0], id[1], id[2], id[3]]),
            data2: u16::from_le_bytes(part(4)),
            data3: u16::from_le_bytes(part(6)),
            data4: std::array::from_fn(|i| id[8 + i]),
        };
        let handle = window.window_handle().map_err(|e| e.to_string())?;
        let RawWindowHandle::Win32(h) = handle.as_raw() else {
            return Err("окно не от Windows".into());
        };
        // SAFETY: окно живо, пока жива ссылка на него; COM на этом потоке уже мог быть
        // поднят окном, повторный вызов это не портит.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let desktops: IVirtualDesktopManager =
                CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL)
                    .map_err(|e| e.to_string())?;
            desktops
                .MoveWindowToDesktop(HWND(h.hwnd.get() as *mut _), &guid)
                .map_err(|e| e.to_string())
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn send(_: &winit::window::Window, _: usize) -> Result<(), String> {
        Err("такие столы есть только в Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn desktop_is_picked_by_its_number() {
        let list: Vec<u8> = (0..32).collect();
        assert_eq!(pick(&list, 1).unwrap()[0], 0);
        assert_eq!(pick(&list, 2).unwrap()[0], 16);
        assert!(pick(&list, 3).unwrap_err().contains("всего их 2"));
        assert!(pick(&list, 0).is_err());
        assert!(
            pick(&[], 1).is_err(),
            "стол один — проводник списка не пишет"
        );
    }
}
