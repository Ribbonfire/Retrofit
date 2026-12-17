//! The window's taskbar and Alt+Tab icon.
//!
//! The icon is the exe's own resource, which build.rs embeds from `assets/retrofit.ico`, loaded at the two sizes
//! Windows asks a window for at its DPI. The title bar shows no icon; dialog.rs hides it.

use std::ptr;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::LoadIconWithScaleDown;
use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, HICON, ICON_BIG, ICON_SMALL, SM_CXICON, SM_CXSMICON, SYSTEM_METRICS_INDEX,
    SendMessageW, WM_SETICON,
};

/// The icon group build.rs writes into the exe.
const RESOURCE: u16 = 1;

/// The window's small and large icons. Both are destroyed on drop, which happens only once the window shows newer
/// ones or is gone.
pub struct Icons {
    small: HICON,
    big: HICON,
}

impl Icons {
    /// Loads the icons for `dpi`: 16 and 32 pixels at 100 %, each taken from the .ico image of that size or scaled
    /// down from the next larger one. An icon that fails to load stays null and the window keeps the system default.
    pub fn load(dpi: u32) -> Self {
        Self {
            small: load(SM_CXSMICON, dpi),
            big: load(SM_CXICON, dpi),
        }
    }

    pub fn show_on(&self, dialog: HWND) {
        // SAFETY: the dialog belongs to this thread, and the icons outlive their use there (see `Icons`).
        unsafe {
            SendMessageW(dialog, WM_SETICON, ICON_SMALL as usize, self.small as isize);
            SendMessageW(dialog, WM_SETICON, ICON_BIG as usize, self.big as isize);
        }
    }
}

impl Drop for Icons {
    fn drop(&mut self) {
        for icon in [self.small, self.big] {
            if !icon.is_null() {
                // SAFETY: LoadIconWithScaleDown created this icon for this value alone, and nothing else frees it.
                unsafe { DestroyIcon(icon) };
            }
        }
    }
}

fn load(metric: SYSTEM_METRICS_INDEX, dpi: u32) -> HICON {
    // SAFETY: a plain query with no pointers.
    let side = unsafe { GetSystemMetricsForDpi(metric, dpi) };
    load_side(side).unwrap_or(ptr::null_mut())
}

fn load_side(side: i32) -> Option<HICON> {
    let mut icon = ptr::null_mut();
    // SAFETY: the exe's own module handle, the group id in MAKEINTRESOURCE form, and a live local for the result.
    let result = unsafe {
        LoadIconWithScaleDown(
            GetModuleHandleW(ptr::null()),
            usize::from(RESOURCE) as *const u16,
            side,
            side,
            &mut icon,
        )
    };
    (result >= 0 && !icon.is_null()).then_some(icon)
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    use super::*;

    // The sizes `assets/retrofit.ico` contains, each drawn on its own pixel grid.
    const DRAWN: [i32; 10] = [16, 20, 24, 30, 32, 36, 40, 48, 64, 256];
    // The opaque dark colour of the nut's hole and outline.
    const DARK: u32 = 0xFF1C_1F2A;

    // Top row first, as 0xAARRGGBB.
    fn pixels(icon: HICON, side: i32) -> Vec<u32> {
        let mut info = ICONINFO::default();
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u32; (side * side) as usize];
        // SAFETY: the icon is live, the bitmaps GetIconInfo hands over are deleted here, and the buffer holds `side`
        // rows of 32-bit pixels as the header describes.
        unsafe {
            assert_ne!(GetIconInfo(icon, &mut info), 0);
            let dc = CreateCompatibleDC(ptr::null_mut());
            let rows = GetDIBits(
                dc,
                info.hbmColor,
                0,
                side as u32,
                pixels.as_mut_ptr().cast(),
                &mut header,
                DIB_RGB_COLORS,
            );
            assert_eq!(rows, side);
            DeleteDC(dc);
            DeleteObject(info.hbmColor);
            DeleteObject(info.hbmMask);
        }
        pixels
    }

    #[test]
    fn the_exe_carries_the_nut_at_every_size_it_was_drawn_at() {
        for side in DRAWN {
            let icon = load_side(side).unwrap_or_else(|| panic!("no {side} px icon in the exe"));
            let pixels = pixels(icon, side);
            // SAFETY: load_side created this icon and it is not used again.
            unsafe { DestroyIcon(icon) };
            let centre = pixels[(side / 2 * side + side / 2) as usize];
            assert_eq!(centre, DARK, "{side} px: the hole");
            assert_eq!(pixels[0] >> 24, 0, "{side} px: a corner is clear");
        }
    }

    #[test]
    fn both_window_icons_load_at_every_scale() {
        for dpi in [96, 120, 144, 192] {
            let icons = Icons::load(dpi);
            assert!(!icons.small.is_null() && !icons.big.is_null(), "{dpi} dpi");
        }
    }
}
