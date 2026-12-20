//! Shape the actual undecorated HWND, including its input region.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{GetWindowRect, IsZoomed},
    },
};

#[derive(Default)]
pub struct Corners {
    applied: Option<(i32, i32, u32, bool)>,
}

impl Corners {
    pub fn update(&mut self, frame: &eframe::Frame, fullscreen: bool) {
        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        let hwnd = handle.hwnd.get() as _;
        // The borrowed HWND remains live on this UI thread for the duration of update.
        unsafe {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect) == 0 {
                return;
            }
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            let dpi = GetDpiForWindow(hwnd);
            let square = fullscreen || IsZoomed(hwnd) != 0;
            let state = (width, height, dpi, square);
            if width <= 0 || height <= 0 || self.applied == Some(state) {
                return;
            }
            let region = if square {
                std::ptr::null_mut()
            } else {
                let diameter = (24. * dpi.max(96) as f32 / 96.).round() as i32;
                let rgn = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
                if rgn.is_null() {
                    return;
                }
                rgn
            };
            // On success ownership transfers to Windows. On failure it stays with us.
            if SetWindowRgn(hwnd, region, 1) != 0 {
                self.applied = Some(state);
            } else if !region.is_null() {
                DeleteObject(region);
            }
        }
    }
}
