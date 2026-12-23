//! The see-through window on top of Emacs, and the messages from Emacs.
//!
//! Emacs writes one line per cursor move to our standard input:
//!   WINDOW X Y WIDTH HEIGHT RRGGBB LENGTH SHORT_LENGTH TRAIL CHAR_WIDTH
//! X and Y count from the top left of that Emacs window's inside. We end when
//! Emacs closes the pipe, so nothing is left behind if Emacs dies.
//!
//! With the argument `--test` it also draws when Emacs isn't in front, and prints
//! how many frames each move took and how long the slowest took to draw. It doesn't
//! wait for the screen then, because Windows hardly draws while the screen is locked.

use crate::motion::{Cursor, Rect, Settings};
use crate::paint;
use std::ffi::c_void;
use std::io::BufRead;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::{Duration, Instant};

type Handle = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Xy {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: Xy,
    private: u32,
}

#[repr(C)]
struct WndClass {
    style: u32,
    proc: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    compression: u32,
    image_size: u32,
    xppm: i32,
    yppm: i32,
    used: u32,
    important: u32,
    colors: [u32; 1],
}

#[repr(C)]
struct Blend {
    op: u8,
    flags: u8,
    alpha: u8,
    format: u8,
}

#[link(name = "user32")]
extern "system" {
    fn SetProcessDPIAware() -> i32;
    fn RegisterClassW(class: *const WndClass) -> u16;
    #[rustfmt::skip]
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *const c_void,
    ) -> Handle;
    fn DefWindowProcW(hwnd: Handle, msg: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, hwnd: Handle, min: u32, max: u32) -> i32;
    fn PeekMessageW(msg: *mut Msg, hwnd: Handle, min: u32, max: u32, remove: u32) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostMessageW(hwnd: Handle, msg: u32, w: usize, l: isize) -> i32;
    fn ShowWindow(hwnd: Handle, cmd: i32) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn ClientToScreen(hwnd: Handle, p: *mut Xy) -> i32;
    #[rustfmt::skip]
    fn UpdateLayeredWindow(
        hwnd: Handle,
        dst_dc: Handle,
        dst: *const Xy,
        size: *const Xy,
        src_dc: Handle,
        src: *const Xy,
        key: u32,
        blend: *const Blend,
        flags: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    #[rustfmt::skip]
    fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut u32,
        section: Handle,
        offset: u32,
    ) -> Handle;
    fn SelectObject(dc: Handle, obj: Handle) -> Handle;
    fn DeleteObject(obj: Handle) -> i32;
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmFlush() -> i32;
}

const WM_APP: u32 = 0x8000;
const WM_QUIT: u32 = 0x12;
/// See-through, clicks pass through, not in Alt-Tab, never takes the focus, on top.
const EX_STYLE: u32 = 0x80000 | 0x20 | 0x80 | 0x0800_0000 | 0x8;
const POPUP: u32 = 0x8000_0000;

struct Move {
    window: usize,
    rect: Rect,
    rgb: u32,
    settings: Settings,
}

/// The newest move. Older ones that weren't drawn yet don't matter.
static NEXT: Mutex<Option<Move>> = Mutex::new(None);

fn parse(line: &str) -> Option<Move> {
    let mut f = line.split_ascii_whitespace();
    let window = f.next()?.parse().ok()?;
    let mut num = || f.next()?.parse::<f32>().ok().filter(|v| v.is_finite());
    let rect = Rect {
        x: num()?,
        y: num()?,
        w: num()?,
        h: num()?,
    };
    let rgb = u32::from_str_radix(f.next()?, 16).ok()?;
    let mut num = || f.next()?.parse::<f32>().ok().filter(|v| v.is_finite());
    let settings = Settings {
        length: num()?,
        short_length: num()?,
        trail: num()?,
        char_width: num()?,
    };
    (rect.w >= 1.0 && rect.h >= 1.0 && settings.char_width >= 1.0).then_some(Move {
        window,
        rect,
        rgb,
        settings,
    })
}

struct Overlay {
    hwnd: Handle,
    dc: Handle,
    bitmap: Handle,
    bits: *mut u32,
    size: (usize, usize),
    visible: bool,
}

impl Overlay {
    fn hide(&mut self) {
        if self.visible {
            unsafe { ShowWindow(self.hwnd, 0) };
            self.visible = false;
        }
    }

    /// Make the picture at least this big.
    fn grow(&mut self, w: usize, h: usize) -> bool {
        if w <= self.size.0 && h <= self.size.1 {
            return true;
        }
        let (w, h) = (w.max(self.size.0), h.max(self.size.1));
        let info = BitmapInfo {
            size: 40,
            width: w as i32,
            height: -(h as i32), // first row on top
            planes: 1,
            bits: 32,
            compression: 0,
            image_size: 0,
            xppm: 0,
            yppm: 0,
            used: 0,
            important: 0,
            colors: [0],
        };
        unsafe {
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(self.dc, &info, 0, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                return false;
            }
            SelectObject(self.dc, bitmap);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            (self.bitmap, self.bits, self.size) = (bitmap, bits, (w, h));
        }
        true
    }

    /// Free the picture: a full-screen one takes tens of megabytes.
    fn shrink(&mut self) {
        if !self.bitmap.is_null() {
            // It can't be deleted while it is in use, so a tiny one takes its place.
            self.size = (0, 0);
            self.grow(1, 1);
        }
    }

    fn draw(&mut self, window: usize, cursor: &Cursor, rgb: u32) -> bool {
        let shape = cursor.shape();
        let (l, t, r, b) = paint::bounds(&shape);
        let (w, h) = ((r - l) as usize, (b - t) as usize);
        // Larger than any screen: something is wrong with the numbers.
        if w > 16384 || h > 16384 || !self.grow(w, h) {
            return false;
        }
        unsafe {
            let pixels = std::slice::from_raw_parts_mut(self.bits, self.size.0 * self.size.1);
            paint::fill(
                pixels,
                self.size.0,
                (w, h),
                (l, t),
                &shape,
                cursor.rect,
                rgb,
            );
            let mut at = Xy { x: l, y: t };
            if ClientToScreen(window as Handle, &mut at) == 0 {
                return false;
            }
            let size = Xy {
                x: w as i32,
                y: h as i32,
            };
            let blend = Blend {
                op: 0,
                flags: 0,
                alpha: 255,
                format: 1,
            };
            #[rustfmt::skip]
            let ok = UpdateLayeredWindow(self.hwnd, null_mut(), &at, &size, self.dc,
                &Xy::default(), 0, &blend, 2);
            if ok != 0 && !self.visible {
                ShowWindow(self.hwnd, 8); // show, but don't activate
                self.visible = true;
            }
            ok != 0
        }
    }
}

/// Wait for the screen's next frame.
fn next_frame() {
    let start = Instant::now();
    let failed = unsafe { DwmFlush() } != 0;
    // It can return at once, for example while the screen is locked.
    if failed || start.elapsed() < Duration::from_micros(500) {
        std::thread::sleep(Duration::from_millis(4));
    }
}

pub fn run() {
    let test = std::env::args().any(|a| a == "--test");
    let name: Vec<u16> = "EmacsCursorTail\0".encode_utf16().collect();
    let mut overlay = unsafe {
        // Emacs counts pixels the same way, so our numbers mean the same on every screen.
        SetProcessDPIAware();
        let class = WndClass {
            style: 0,
            proc: DefWindowProcW,
            cls_extra: 0,
            wnd_extra: 0,
            instance: null_mut(),
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu: null(),
            name: name.as_ptr(),
        };
        RegisterClassW(&class);
        #[rustfmt::skip]
        let hwnd = CreateWindowExW(EX_STYLE, name.as_ptr(), name.as_ptr(), POPUP, 0, 0, 1, 1,
            null_mut(), null_mut(), null_mut(), null());
        let dc = CreateCompatibleDC(null_mut());
        if hwnd.is_null() || dc.is_null() {
            std::process::exit(1);
        }
        Overlay {
            hwnd,
            dc,
            bitmap: null_mut(),
            bits: null_mut(),
            size: (0, 0),
            visible: false,
        }
    };

    let to = overlay.hwnd as usize;
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Some(m) = parse(&line) {
                *NEXT.lock().unwrap() = Some(m);
                unsafe { PostMessageW(to as Handle, WM_APP, 0, 0) };
            }
        }
        std::process::exit(0);
    });

    let mut cursor = Cursor::default();
    let mut window = 0; // the Emacs window the cursor was last in
    let mut rgb = 0;
    let mut msg: Msg = unsafe { std::mem::zeroed() };
    // Asleep here whenever nothing moves.
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        unsafe { DispatchMessageW(&msg) };
        let mut last: Option<Instant> = None;
        let start = Instant::now();
        let (mut frames, mut slowest) = (0, Duration::ZERO);
        loop {
            if let Some(m) = NEXT.lock().unwrap().take() {
                if m.window == window {
                    cursor.go(m.rect, &m.settings);
                } else {
                    window = m.window;
                    cursor.place(m.rect);
                }
                rgb = m.rgb;
            } else if last.is_none() {
                break; // some other message from Windows
            }
            let now = Instant::now();
            let dt = last.map_or(1.0 / 120.0, |l| (now - l).as_secs_f32());
            last = Some(now);
            let moving = cursor.update(dt);
            let in_front = test || unsafe { GetForegroundWindow() } as usize == window;
            let drawn = moving && in_front && overlay.draw(window, &cursor, rgb);
            if !drawn {
                if test {
                    let how = if moving { "FAILED" } else { "done" };
                    println!(
                        "{how} {frames} frames {:?}, slowest {slowest:?}",
                        start.elapsed()
                    );
                }
                cursor.place(cursor.rect);
                overlay.hide();
                overlay.shrink();
                break;
            }
            frames += 1;
            slowest = slowest.max(now.elapsed());
            if test {
                std::thread::sleep(Duration::from_millis(8));
            } else {
                next_frame();
            }
            while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, 1) } != 0 {
                if msg.message == WM_QUIT {
                    return;
                }
                unsafe { DispatchMessageW(&msg) };
            }
        }
    }
}
