//! Two things that Windows leaves to a program.
use super::settings::within;
use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    },
    UI::WindowsAndMessaging::{
        GetClientRect, GetCursorPos, GetWindowRect, IsIconic, IsZoomed, SetCursorPos, SetWindowPos,
        WindowFromPoint, SWP_NOACTIVATE, SWP_NOZORDER,
    },
};

pub struct Frame {
    window: HWND,
    /// The place of the window has been looked at since the app began.
    placed: bool,
    /// Windows said that the pointer left, and nothing about it since.
    pointer_left: bool,
}

impl Frame {
    pub fn new(cc: &eframe::CreationContext) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        Some(Self {
            window: handle.hwnd.get() as HWND,
            placed: false,
            pointer_left: false,
        })
    }

    pub fn look(&mut self, events: &[egui::Event]) {
        self.come_into_sight();
        self.keep_pointer(events);
    }

    /// The window opens where it was closed. That can be on a screen that is gone, or partly below this one.
    fn come_into_sight(&mut self) {
        // SAFETY: the window belongs to this process and lives as long as the app. All structures are ours.
        unsafe {
            if self.placed || IsZoomed(self.window) != 0 || IsIconic(self.window) != 0 {
                return;
            }
            self.placed = true;
            let mut at = RECT::default();
            let mut screen = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let nearest = MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST);
            if GetWindowRect(self.window, &mut at) == 0
                || GetMonitorInfoW(nearest, &mut screen) == 0
            {
                return;
            }
            let room = screen.rcWork;
            let (left, width) = within((at.left, at.right), (room.left, room.right));
            let (top, height) = within((at.top, at.bottom), (room.top, room.bottom));
            if (left, top, width, height)
                != (at.left, at.top, at.right - at.left, at.bottom - at.top)
            {
                let how = SWP_NOACTIVATE | SWP_NOZORDER;
                let none = std::ptr::null_mut();
                SetWindowPos(self.window, none, left, top, width, height, how);
            }
        }
    }

    /// When something covers the window for a moment, Windows says that the pointer left it. When it is back at the same
    /// place nobody says so, and until it moves every press is lost. So it moves by the smallest step there is.
    fn keep_pointer(&mut self, events: &[egui::Event]) {
        for event in events {
            match event {
                egui::Event::PointerGone => self.pointer_left = true,
                egui::Event::PointerMoved(_) => self.pointer_left = false,
                _ => {}
            }
        }
        if !self.pointer_left {
            return;
        }
        let (mut at, mut inside) = (POINT::default(), RECT::default());
        // SAFETY: as above.
        unsafe {
            if GetCursorPos(&mut at) == 0 || WindowFromPoint(at) != self.window {
                return;
            }
            let mut there = at;
            if ScreenToClient(self.window, &mut there) == 0
                || GetClientRect(self.window, &mut inside) == 0
                || !(0..inside.right).contains(&there.x)
                || !(0..inside.bottom).contains(&there.y)
            {
                return;
            }
            let step = if there.x > 0 { -1 } else { 1 };
            SetCursorPos(at.x + step, at.y);
        }
        self.pointer_left = false;
    }
}
