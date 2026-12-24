//! What Emacs says about the cursor, one line for each move:
//!   WINDOW X Y WIDTH HEIGHT RRGGBB LENGTH SHORT_LENGTH TRAIL CHAR_WIDTH
//! X and Y count from the top left of that Emacs window's inside.

use crate::motion::{Rect, Settings};

pub struct Move {
    /// Linux finds the window by itself.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub window: usize,
    pub rect: Rect,
    pub rgb: u32,
    pub settings: Settings,
}

pub fn parse(line: &str) -> Option<Move> {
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
