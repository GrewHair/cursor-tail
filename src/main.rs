//! Draws a Neovide-like cursor tail over an Emacs window. See README.md.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod message;
mod motion;
mod paint;

#[cfg(windows)]
mod overlay;

#[cfg(windows)]
fn main() {
    overlay::run();
}

/// Elsewhere there is no window: write the frames of one jump as pictures, to look at.
/// Usage: cursor-tail DIR FROM_X FROM_Y TO_X TO_Y
#[cfg(not(windows))]
fn main() -> std::io::Result<()> {
    use motion::{Cursor, Rect, Settings};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize| args[i].parse::<f32>().unwrap();
    let to = Rect {
        x: n(3),
        y: n(4),
        w: 16.0,
        h: 30.0,
    };
    let mut c = Cursor::default();
    c.place(Rect {
        x: n(1),
        y: n(2),
        ..to
    });
    c.go(
        to,
        &Settings {
            length: 0.15,
            short_length: 0.04,
            trail: 1.0,
            char_width: 16.0,
        },
    );
    let (w, h) = (1000usize, 700usize);
    for frame in 0..60 {
        let more = c.update(1.0 / 60.0);
        let mut px = vec![0u32; w * h];
        paint::fill(&mut px, w, (w, h), (0, 0), &c.shape(), to, 0xbd93f9);
        let mut out = format!("P6 {w} {h} 255\n").into_bytes();
        for p in &px {
            let under = 255 - (p >> 24);
            for (shift, back) in [(16, 0x28), (8, 0x2a), (0, 0x36)] {
                out.push(((p >> shift & 255) + back * under / 255) as u8);
            }
        }
        std::fs::write(format!("{}/{frame:02}.ppm", args[0]), out)?;
        if !more {
            break;
        }
    }
    Ok(())
}
