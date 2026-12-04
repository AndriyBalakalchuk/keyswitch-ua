//! Windows system tray icon (`Shell_NotifyIconW`): left-click opens Settings, right-click opens minimal menu.
#![cfg_attr(windows, expect(unsafe_code, reason = "calls into Win32"))]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::{null, null_mut};

use ks_cast::To as _;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateBitmap, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, HICON, ICONINFO,
    MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, PostMessageW, SM_CXSMICON, SetForegroundWindow,
    SetMenuDefaultItem, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN, TrackPopupMenuEx, WM_NULL,
};

use crate::tray_icon::{Ink, SUPERSAMPLING, badge_text, fitted_ink, render, scaled_bgra};
use crate::tray_model::{TrayAction, TrayState, menu_entries};
use crate::windows_native::wide;

const ICON_ID: u32 = 1;
const FONT_FACE: &str = "Segoe UI Semibold";
const FONT_WEIGHT_NORMAL: i32 = 400;
const DEFAULT_SMALL_ICON_PIXELS: i32 = 16;
const GLYPH_BITMAP_CANVASES: usize = 2;

thread_local! {
    static INKS: RefCell<HashMap<(&'static str, usize), Option<Ink>>> = RefCell::new(HashMap::new());
}

fn copy_text(target: &mut [u16], text: &str) {
    let limit = target.len().saturating_sub(1);
    for (slot, unit) in target.iter_mut().zip(text.encode_utf16().take(limit)) {
        *slot = unit;
    }
}

unsafe fn dib_section(size: usize) -> Option<(windows_sys::Win32::Graphics::Gdi::HBITMAP, *mut u8)> {
    // SAFETY: BITMAPINFO is plain zeroable Win32 data.
    let mut header: BITMAPINFO = unsafe { std::mem::zeroed() };
    header.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>().low::<u32>(),
        biWidth: size.low::<i32>(),
        biHeight: -size.low::<i32>(),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut bits: *mut core::ffi::c_void = null_mut();
    // SAFETY: valid 32-bit DIB section request.
    let bitmap = unsafe { CreateDIBSection(null_mut(), &raw const header, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0) };
    if bitmap.is_null() || bits.is_null() { None } else { Some((bitmap, bits.cast::<u8>())) }
}

fn crop_ink(coverage: &[u8], size: usize) -> Option<Ink> {
    let (mut left, mut top, mut right, mut bottom) = (size, size, 0, 0);
    for y in 0..size {
        for x in 0..size {
            if coverage[y * size + x] > 0 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right <= left || bottom <= top {
        return None;
    }
    let width = right - left;
    let height = bottom - top;
    let mut out = Vec::with_capacity(width * height);
    for y in top..bottom {
        out.extend_from_slice(&coverage[y * size + left..y * size + right]);
    }
    Some(Ink { width, height, coverage: out })
}

fn glyph_ink(text: &str, font_height: i32, size: usize) -> Option<Ink> {
    let units: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: all GDI handles created here are released before returning.
    unsafe {
        let (bitmap, bits) = dib_section(size)?;
        let hdc = CreateCompatibleDC(null_mut());
        let face = wide(FONT_FACE);
        let font = CreateFontW(
            -font_height,
            0,
            0,
            0,
            FONT_WEIGHT_NORMAL,
            0,
            0,
            0,
            DEFAULT_CHARSET.to::<u32>(),
            OUT_DEFAULT_PRECIS.to::<u32>(),
            CLIP_DEFAULT_PRECIS.to::<u32>(),
            ANTIALIASED_QUALITY.to::<u32>(),
            DEFAULT_PITCH.to::<u32>(),
            face.as_ptr(),
        );
        let old_bitmap = SelectObject(hdc, bitmap);
        let old_font = SelectObject(hdc, font);
        std::ptr::write_bytes(bits, 0, size * size * 4);
        SetBkMode(hdc, TRANSPARENT.bits::<i32>());
        SetTextColor(hdc, 0x00FF_FFFF);
        TextOutW(hdc, 0, 0, units.as_ptr(), units.len().low::<i32>());
        let pixels = std::slice::from_raw_parts(bits, size * size * 4);
        let coverage: Vec<u8> = pixels.as_chunks::<4>().0.iter().map(|pixel| pixel[1]).collect();
        SelectObject(hdc, old_font);
        SelectObject(hdc, old_bitmap);
        DeleteObject(font);
        DeleteObject(bitmap);
        DeleteDC(hdc);
        crop_ink(&coverage, size)
    }
}

fn build_hicon(state: &TrayState, icon_size: usize) -> Option<HICON> {
    let canvas_size = icon_size * SUPERSAMPLING;
    let label = badge_text(state);
    let ink = INKS.with(|cache| {
        let mut map = cache.borrow_mut();
        map.entry((label, canvas_size))
            .or_insert_with(|| fitted_ink(canvas_size, |h| glyph_ink(label, h, canvas_size * GLYPH_BITMAP_CANVASES)))
            .clone()
    });
    let canvas = render(state, canvas_size, ink.as_ref());
    let bgra = scaled_bgra(&canvas, icon_size);
    // SAFETY: builds an HICON from valid DIB bitmaps and cleans up intermediate bitmaps.
    unsafe {
        let (color_bmp, bits) = dib_section(icon_size)?;
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits, bgra.len());
        let mask_bmp = CreateBitmap(icon_size.low::<i32>(), icon_size.low::<i32>(), 1, 1, null());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask_bmp, hbmColor: color_bmp };
        let icon = CreateIconIndirect(&raw const info);
        DeleteObject(mask_bmp);
        DeleteObject(color_bmp);
        if icon.is_null() { None } else { Some(icon) }
    }
}

pub struct Tray {
    window: HWND,
    callback_message: u32,
    state: RefCell<TrayState>,
    icon: Cell<HICON>,
    added: Cell<bool>,
}

impl Tray {
    #[must_use]
    pub fn new(window: HWND, callback_message: u32, initial: TrayState) -> Self {
        let tray = Tray {
            window,
            callback_message,
            state: RefCell::new(initial),
            icon: Cell::new(null_mut()),
            added: Cell::new(false),
        };
        tray.add();
        tray
    }

    fn icon_pixels(&self) -> usize {
        // SAFETY: queries DPI for our own window handle.
        let dpi = unsafe { GetDpiForWindow(self.window) };
        let px = if dpi > 0 {
            // SAFETY: valid Win32 system metric query.
            unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }
        } else {
            DEFAULT_SMALL_ICON_PIXELS
        };
        usize::try_from(px.max(DEFAULT_SMALL_ICON_PIXELS)).unwrap_or(16)
    }

    fn notify_data(&self, icon: HICON, tip: &str, flags: u32) -> NOTIFYICONDATAW {
        // SAFETY: zero-initialized NOTIFYICONDATAW with cbSize set.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>().low::<u32>();
        data.hWnd = self.window;
        data.uID = ICON_ID;
        data.uFlags = flags;
        data.uCallbackMessage = self.callback_message;
        data.hIcon = icon;
        let mut tip_buf = [0u16; 128];
        copy_text(&mut tip_buf, tip);
        data.szTip = tip_buf;
        data
    }

    pub fn add(&self) {
        let state = self.state.borrow().clone();
        let Some(new_icon) = build_hicon(&state, self.icon_pixels()) else {
            return;
        };
        let old = self.icon.replace(new_icon);
        let data = self.notify_data(new_icon, &state.title(), NIF_ICON | NIF_MESSAGE | NIF_TIP);
        // SAFETY: adds tray icon for owned window.
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &raw const data) } != 0;
        self.added.set(ok);
        if !old.is_null() {
            // SAFETY: destroys previous HICON.
            unsafe { DestroyIcon(old) };
        }
    }

    pub fn update(&self, state: TrayState) {
        *self.state.borrow_mut() = state.clone();
        let Some(new_icon) = build_hicon(&state, self.icon_pixels()) else {
            return;
        };
        let old = self.icon.replace(new_icon);
        let action = if self.added.get() { NIM_MODIFY } else { NIM_ADD };
        let data = self.notify_data(new_icon, &state.title(), NIF_ICON | NIF_MESSAGE | NIF_TIP);
        // SAFETY: updates tray icon for owned window.
        if unsafe { Shell_NotifyIconW(action, &raw const data) } != 0 {
            self.added.set(true);
        }
        if !old.is_null() {
            // SAFETY: destroys previous HICON.
            unsafe { DestroyIcon(old) };
        }
    }

    pub fn show_menu(&self) -> Option<TrayAction> {
        let entries = menu_entries(&self.state.borrow());
        // SAFETY: builds, displays, and destroys a Win32 popup menu on the owner thread.
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            for (index, entry) in entries.iter().enumerate() {
                let cmd_id = index + 1;
                if entry.separator {
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                    continue;
                }
                let mut flags = MF_STRING;
                if !entry.enabled || entry.action.is_none() {
                    flags |= MF_GRAYED;
                }
                if entry.checked == Some(true) {
                    flags |= MF_CHECKED;
                }
                let text = wide(&entry.label);
                AppendMenuW(menu, flags, cmd_id, text.as_ptr());
                if entry.default {
                    SetMenuDefaultItem(menu, cmd_id.low::<u32>(), 0);
                }
            }
            let mut cursor = POINT { x: 0, y: 0 };
            GetCursorPos(&raw mut cursor);
            SetForegroundWindow(self.window);
            let picked = TrackPopupMenuEx(
                menu,
                TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_BOTTOMALIGN,
                cursor.x,
                cursor.y,
                self.window,
                null(),
            );
            PostMessageW(self.window, WM_NULL, 0, 0);
            DestroyMenu(menu);
            if picked <= 0 {
                return None;
            }
            usize::try_from(picked - 1).ok().and_then(|i| entries.get(i)).and_then(|e| e.action)
        }
    }

    pub fn close(&self) {
        if self.added.replace(false) {
            let data = self.notify_data(null_mut(), "", 0);
            // SAFETY: removes tray icon owned by this window.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) };
        }
        let old = self.icon.replace(null_mut());
        if !old.is_null() {
            // SAFETY: destroys owned HICON.
            unsafe { DestroyIcon(old) };
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.close();
    }
}
