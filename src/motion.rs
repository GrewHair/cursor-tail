//! How the four corners of the cursor move.
//!
//! The same maths as Neovide's cursor (MIT, Copyright (c) 2023 Neovide Contributors):
//! https://github.com/neovide/neovide/blob/e91965a4a9de92a3e95eb776b191ef9cccb071b4/src/renderer/cursor_renderer/mod.rs
//! https://github.com/neovide/neovide/blob/e91965a4a9de92a3e95eb776b191ef9cccb071b4/src/renderer/animation_utils.rs

pub type Point = (f32, f32);

/// Where the cursor is, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Seconds until the tail has caught up.
    pub length: f32,
    /// The same for tiny sideways moves, such as typing.
    pub short_length: f32,
    /// 1: the front jumps and the tail follows. 0: the cursor flies as one block.
    pub trail: f32,
    /// How wide a character is. The cursor itself can be a thin bar.
    pub char_width: f32,
}

/// Top left, top right, bottom right, bottom left; relative to the middle.
const CORNERS: [Point; 4] = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];

/// A spring that comes to rest without swinging past its target.
#[derive(Clone, Copy, Default)]
struct Spring {
    position: f32,
    velocity: f32,
}

impl Spring {
    fn update(&mut self, dt: f32, length: f32) -> bool {
        if length <= dt || self.position == 0.0 {
            *self = Spring::default();
            return false;
        }
        // 4 / length: within 2% of the target after `length` seconds.
        let omega = 4.0 / length;
        let a = self.position;
        let b = self.position * omega + self.velocity;
        let c = (-omega * dt).exp();
        self.position = (a + b * dt) * c;
        self.velocity = c * (-a * omega - b * dt * omega + b);
        // Neovide stops at 0.01; the last bit takes long and can't be seen.
        if self.position.abs() < 0.25 {
            *self = Spring::default();
            return false;
        }
        true
    }
}

#[derive(Clone, Copy, Default)]
struct Corner {
    now: Point,
    target: Point,
    x: Spring,
    y: Spring,
    length: f32,
}

#[derive(Default)]
pub struct Cursor {
    corners: [Corner; 4],
    pub rect: Rect,
}

fn corner_of(rect: Rect, i: usize) -> Point {
    (
        rect.x + (CORNERS[i].0 + 0.5) * rect.w,
        rect.y + (CORNERS[i].1 + 0.5) * rect.h,
    )
}

fn normalize(p: Point) -> Point {
    let len = p.0.hypot(p.1);
    if len > 0.0 {
        (p.0 / len, p.1 / len)
    } else {
        (0.0, 0.0)
    }
}

impl Cursor {
    /// Be at `rect` at once.
    pub fn place(&mut self, rect: Rect) {
        self.rect = rect;
        for (i, c) in self.corners.iter_mut().enumerate() {
            let p = corner_of(rect, i);
            *c = Corner {
                now: p,
                target: p,
                ..Corner::default()
            };
        }
    }

    /// Start moving to `rect`, from wherever the corners are now.
    pub fn go(&mut self, rect: Rect, s: &Settings) {
        // How well does each corner point the way we're going? Those lead.
        let mut ahead = [0.0f32; 4];
        for (i, c) in self.corners.iter().enumerate() {
            let to = corner_of(rect, i);
            let travel = normalize((to.0 - c.target.0, to.1 - c.target.1));
            let dir = normalize(CORNERS[i]);
            ahead[i] = travel.0 * dir.0 + travel.1 * dir.1;
        }
        let min = ahead.iter().copied().fold(f32::INFINITY, f32::min);
        let max = ahead.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        for (i, c) in self.corners.iter_mut().enumerate() {
            let to = corner_of(rect, i);
            let cells = (
                (to.0 - c.target.0) / s.char_width,
                (to.1 - c.target.1) / rect.h,
            );
            c.length = if cells.0.abs() <= 2.001 && cells.1.abs() < 0.001 {
                s.length.min(s.short_length)
            } else {
                let front = s.length * (1.0 - s.trail).clamp(0.0, 1.0);
                let lead = if max > min {
                    (ahead[i] - min) / (max - min)
                } else {
                    1.0
                };
                s.length + (front - s.length) * lead
            };
            c.x.position = to.0 - c.now.0;
            c.y.position = to.1 - c.now.1;
            c.target = to;
        }
        self.rect = rect;
    }

    /// Let `dt` seconds pass. False once everything has arrived.
    pub fn update(&mut self, dt: f32) -> bool {
        let mut moving = false;
        for c in &mut self.corners {
            moving |= c.x.update(dt, c.length);
            moving |= c.y.update(dt, c.length);
            c.now = (c.target.0 - c.x.position, c.target.1 - c.y.position);
        }
        moving
    }

    pub fn shape(&self) -> [Point; 4] {
        self.corners.map(|c| c.now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Settings = Settings {
        length: 0.15,
        short_length: 0.04,
        trail: 1.0,
        char_width: 16.0,
    };
    const A: Rect = Rect {
        x: 100.0,
        y: 100.0,
        w: 16.0,
        h: 30.0,
    };

    fn run(c: &mut Cursor) -> f32 {
        let mut t = 0.0;
        while c.update(1.0 / 60.0) {
            t += 1.0 / 60.0;
            assert!(t < 2.0, "never stops");
        }
        t
    }

    #[test]
    fn arrives_exactly() {
        for (x, y) in [
            (900.0, 100.0),
            (100.0, 900.0),
            (0.0, 0.0),
            (1500.5, 7.0),
            (116.0, 100.0),
        ] {
            let mut c = Cursor::default();
            c.place(A);
            let to = Rect { x, y, ..A };
            c.go(to, &S);
            let t = run(&mut c);
            assert_eq!(c.shape(), [0, 1, 2, 3].map(|i| corner_of(to, i)));
            assert!(t < 0.6, "{t}");
        }
    }

    #[test]
    fn front_jumps_and_tail_follows() {
        let mut c = Cursor::default();
        c.place(A);
        c.go(
            Rect {
                x: 100.0,
                y: 900.0,
                ..A
            },
            &S,
        );
        c.update(1.0 / 60.0);
        let s = c.shape();
        assert_eq!(s[2].1, 930.0);
        assert_eq!(s[3].1, 930.0);
        assert!(s[0].1 < 300.0 && s[1].1 < 300.0, "{s:?}");
    }

    #[test]
    fn typing_is_quicker() {
        let mut c = Cursor::default();
        c.place(A);
        c.go(Rect { x: 116.0, ..A }, &S);
        assert!(run(&mut c) < 0.12);
    }

    #[test]
    fn typing_with_a_thin_cursor_is_quick_too() {
        let bar = Rect { w: 2.0, ..A };
        let mut c = Cursor::default();
        c.place(bar);
        c.go(Rect { x: 116.0, ..bar }, &S);
        assert!(run(&mut c) < 0.12);
        c.go(Rect { x: 900.0, ..bar }, &S);
        assert!(run(&mut c) > 0.15);
    }

    #[test]
    fn same_place_or_changed_midway() {
        let mut c = Cursor::default();
        c.place(A);
        c.go(A, &S);
        assert!(!c.update(0.016));
        c.go(Rect { x: 900.0, ..A }, &S);
        c.update(0.03);
        c.go(A, &S);
        run(&mut c);
        assert_eq!(c.shape()[0], (100.0, 100.0));
    }
}
