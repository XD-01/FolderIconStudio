use crate::settings::AppTheme;

#[cfg(windows)]
pub fn sync(frame: &eframe::Frame, theme: AppTheme) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DwmSetWindowAttribute,
    };

    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut core::ffi::c_void);
    let dark = !matches!(theme, AppTheme::Light);
    let caption = if dark {
        rgb(23, 27, 32)
    } else {
        rgb(247, 249, 251)
    };
    let text = if dark {
        rgb(226, 232, 238)
    } else {
        rgb(32, 39, 46)
    };
    let border = if dark {
        rgb(32, 38, 45)
    } else {
        rgb(224, 232, 240)
    };
    unsafe {
        let value = if dark { 1_i32 } else { 0_i32 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        for (attribute, color) in [
            (DWMWA_CAPTION_COLOR, caption),
            (DWMWA_TEXT_COLOR, text),
            (DWMWA_BORDER_COLOR, border),
        ] {
            let _ = DwmSetWindowAttribute(
                hwnd,
                attribute,
                &color as *const _ as *const _,
                std::mem::size_of::<COLORREF>() as u32,
            );
        }
    }
}

#[cfg(windows)]
fn rgb(red: u8, green: u8, blue: u8) -> u32 {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}

#[cfg(not(windows))]
pub fn sync(_frame: &eframe::Frame, _theme: AppTheme) {}
