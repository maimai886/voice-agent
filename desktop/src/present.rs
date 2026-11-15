//! 把畫好的光球貼到透明視窗上。Mac：設成視窗內容的 CALayer；Windows：分層視窗（UpdateLayeredWindow），每個像素有自己的透明度。
//! 另外放一個「確定／取消」對話框（清除記憶用）。

use winit::window::Window;

#[cfg(target_os = "macos")]
mod imp {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::{NSRect, NSString};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;
    use winit::window::Window;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
        static kCGColorSpaceSRGB: *const c_void;
        fn CGDataProviderCreateWithCFData(data: *const c_void) -> *mut c_void;
        fn CGImageCreate(w: usize, h: usize, bpc: usize, bpp: usize, bpr: usize, cs: *mut c_void, info: u32, provider: *mut c_void,
                         decode: *const f64, interp: bool, intent: i32) -> *mut c_void;
        fn CGImageRelease(i: *mut c_void);
        fn CGDataProviderRelease(p: *mut c_void);
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFDataCreate(alloc: *const c_void, bytes: *const u8, len: isize) -> *const c_void;
        fn CFRelease(x: *const c_void);
    }

    pub struct Presenter {
        layer: *mut AnyObject,
        cs: *mut c_void,
    }

    impl Presenter {
        pub fn new(window: &Window, scale: f64) -> Option<Self> {
            let RawWindowHandle::AppKit(h) = window.window_handle().ok()?.as_raw() else { return None };
            unsafe {
                let view = h.ns_view.as_ptr() as *mut AnyObject;
                let _: () = msg_send![view, setWantsLayer: true];
                let root: *mut AnyObject = msg_send![view, layer];
                let layer: *mut AnyObject = msg_send![class!(CALayer), new];
                let bounds: NSRect = msg_send![view, bounds];
                let _: () = msg_send![layer, setFrame: bounds];
                let _: () = msg_send![layer, setContentsScale: scale];
                let gravity = NSString::from_str("resize");
                let _: () = msg_send![layer, setContentsGravity: &*gravity];
                let _: () = msg_send![layer, setAutoresizingMask: 18u32]; // 寬高跟著變
                let _: () = msg_send![root, addSublayer: layer];

                Some(Presenter { layer, cs: CGColorSpaceCreateWithName(kCGColorSpaceSRGB) })
            }
        }

        /// rgba：預乘透明度的 RGBA。
        pub fn show(&mut self, rgba: &[u8], w: usize, h: usize) {
            unsafe {
                let data = CFDataCreate(std::ptr::null(), rgba.as_ptr(), rgba.len() as isize);
                let provider = CGDataProviderCreateWithCFData(data);
                // kCGImageAlphaPremultipliedLast = 1
                let img = CGImageCreate(w, h, 8, 32, w * 4, self.cs, 1, provider, std::ptr::null(), false, 0);
                let _: () = msg_send![class!(CATransaction), begin];
                let _: () = msg_send![class!(CATransaction), setDisableActions: true];
                let _: () = msg_send![self.layer, setContents: img as *mut AnyObject];
                let _: () = msg_send![class!(CATransaction), commit];
                CGImageRelease(img);
                CGDataProviderRelease(provider);
                CFRelease(data);
            }
        }
    }

    /// 跟舊版一樣浮在一般浮動視窗之上（NSStatusWindowLevel），出現時不要縮放動畫。
    pub fn setup_window(window: &Window) {
        let Ok(h) = window.window_handle() else { return };
        let RawWindowHandle::AppKit(h) = h.as_raw() else { return };
        unsafe {
            let view = h.ns_view.as_ptr() as *mut AnyObject;
            let win: *mut AnyObject = msg_send![view, window];
            if !win.is_null() {
                let _: () = msg_send![win, setLevel: 25isize];
                let _: () = msg_send![win, setAnimationBehavior: 2isize];
            }
        }
    }

    pub fn debug_frame(window: &Window) -> String {
        let Ok(h) = window.window_handle() else { return String::new() };
        let RawWindowHandle::AppKit(h) = h.as_raw() else { return String::new() };
        unsafe {
            let view = h.ns_view.as_ptr() as *mut AnyObject;
            let win: *mut AnyObject = msg_send![view, window];
            let f: NSRect = msg_send![win, frame];
            let b: NSRect = msg_send![view, bounds];
            let scr: *mut AnyObject = msg_send![win, screen];
            let sf: NSRect = if scr.is_null() { NSRect::ZERO } else { msg_send![scr, frame] };
            let vis: bool = msg_send![win, isVisible];
            let occ: usize = msg_send![win, occlusionState];
            let opaque: bool = msg_send![win, isOpaque];
            let level: isize = msg_send![win, level];
            let ignores: bool = msg_send![win, ignoresMouseEvents];
            let layer: *mut AnyObject = msg_send![view, layer];
            let lopaque: bool = if layer.is_null() { false } else { msg_send![layer, isOpaque] };
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let policy: isize = msg_send![app, activationPolicy];
            format!("Dock圖示={} NSWindow frame {:?} view {:?} screen {:?} 看得到={vis} 沒被擋={} 不透明={opaque} 層級={level} 點擊穿透={ignores} layer不透明={lopaque}", policy == 0, f, b, sf, occ & 2 != 0)
        }
    }

    /// 確定／取消對話框（主執行緒）。
    pub fn confirm(title: &str, message: &str, ok: &str, cancel: &str) -> bool {
        unsafe {
            let alert: *mut AnyObject = msg_send![class!(NSAlert), new];
            let _: () = msg_send![alert, setMessageText: &*NSString::from_str(title)];
            let _: () = msg_send![alert, setInformativeText: &*NSString::from_str(message)];
            let _: *mut AnyObject = msg_send![alert, addButtonWithTitle: &*NSString::from_str(ok)];
            let _: *mut AnyObject = msg_send![alert, addButtonWithTitle: &*NSString::from_str(cancel)];
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, activateIgnoringOtherApps: true];
            let r: isize = msg_send![alert, runModal];
            let _: () = msg_send![alert, release];
            r == 1000
        }
    }

    /// 系統設定的「減少動態效果」。
    pub fn reduce_motion() -> bool {
        unsafe {
            let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            msg_send![ws, accessibilityDisplayShouldReduceMotion]
        }
    }
}

#[cfg(windows)]
mod imp {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, MessageBoxW, SetWindowLongPtrW, UpdateLayeredWindow, GWL_EXSTYLE, IDOK, MB_OKCANCEL, MB_TOPMOST, ULW_ALPHA,
        WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    };
    use winit::window::Window;

    pub struct Presenter {
        hwnd: HWND,
        dc: HDC,
        bmp: HBITMAP,
        bits: *mut u8,
        w: usize,
        h: usize,
    }

    impl Presenter {
        pub fn new(window: &Window, _scale: f64) -> Option<Self> {
            let RawWindowHandle::Win32(h) = window.window_handle().ok()?.as_raw() else { return None };
            let hwnd = HWND(h.hwnd.get() as *mut _);
            unsafe {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0) as isize);
                let screen = GetDC(None);
                let dc = CreateCompatibleDC(Some(screen));
                ReleaseDC(None, screen);
                Some(Presenter { hwnd, dc, bmp: HBITMAP::default(), bits: std::ptr::null_mut(), w: 0, h: 0 })
            }
        }

        /// bgra：預乘透明度的 BGRA。
        pub fn show(&mut self, bgra: &[u8], w: usize, h: usize) {
            unsafe {
                if self.w != w || self.h != h {
                    if !self.bmp.is_invalid() {
                        let _ = DeleteObject(self.bmp.into());
                    }
                    let mut info = BITMAPINFO::default();
                    info.bmiHeader = BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w as i32,
                        biHeight: -(h as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    };
                    let mut bits = std::ptr::null_mut();
                    let Ok(bmp) = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else { return };
                    SelectObject(self.dc, bmp.into());
                    self.bmp = bmp;
                    self.bits = bits as *mut u8;
                    self.w = w;
                    self.h = h;
                }
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), self.bits, w * h * 4);
                let size = SIZE { cx: w as i32, cy: h as i32 };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let _ = UpdateLayeredWindow(self.hwnd, None, None, Some(&size), Some(self.dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            }
        }
    }

    impl Drop for Presenter {
        fn drop(&mut self) {
            unsafe {
                if !self.bmp.is_invalid() {
                    let _ = DeleteObject(self.bmp.into());
                }
                let _ = DeleteDC(self.dc);
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn confirm(title: &str, message: &str, _ok: &str, _cancel: &str) -> bool {
        let (t, m) = (wide(title), wide(message));
        unsafe { MessageBoxW(None, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), MB_OKCANCEL | MB_TOPMOST) == IDOK }
    }

    pub fn reduce_motion() -> bool {
        false
    }

    pub fn setup_window(_: &winit::window::Window) {}
}

#[cfg(not(any(target_os = "macos", windows)))]
mod imp {
    pub struct Presenter;
    impl Presenter {
        pub fn new(_: &winit::window::Window, _: f64) -> Option<Self> {
            None
        }
        pub fn show(&mut self, _: &[u8], _: usize, _: usize) {}
    }
    pub fn confirm(_: &str, _: &str, _: &str, _: &str) -> bool {
        false
    }
    pub fn reduce_motion() -> bool {
        false
    }

    pub fn setup_window(_: &winit::window::Window) {}
}

pub use imp::{confirm, reduce_motion, setup_window, Presenter};
#[cfg(target_os = "macos")]
pub use imp::debug_frame;

/// 視窗要的像素格式：Mac 用 RGBA，Windows 用 BGRA。
pub fn pixels(orb: &crate::orb::Orb, out: &mut Vec<u8>) {
    if cfg!(windows) {
        orb.bgra8(out)
    } else {
        orb.rgba8(out)
    }
}

#[allow(dead_code)]
pub fn unused(_: &Window) {}
