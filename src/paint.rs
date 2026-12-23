//! Fills the cursor's shape with smooth edges.

use crate::motion::{Point, Rect};

/// Thin rows per pixel row. More gives smoother slanted edges.
const ROWS: i32 = 4;

/// The whole pixels around `shape`: left, top, right, bottom (the last two not included).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn bounds(shape: &[Point; 4]) -> (i32, i32, i32, i32) {
    let f = |v: fn(&Point) -> f32| {
        let it = shape.iter().map(v);
        (
            it.clone().fold(f32::INFINITY, f32::min).floor() as i32,
            it.fold(f32::NEG_INFINITY, f32::max).ceil() as i32,
        )
    };
    let (l, r) = f(|p| p.0);
    let (t, b) = f(|p| p.1);
    (l, t, r.max(l + 1), b.max(t + 1))
}

/// Draw `shape` into `pixels`, whose first pixel is at `origin`. Each pixel is
/// 0xAARRGGBB with the colour already multiplied by its opacity, as Windows wants it.
/// `hole` stays clear: Emacs draws the real cursor there, with the letter in it.
pub fn fill(
    pixels: &mut [u32],
    stride: usize,
    (width, height): (usize, usize),
    origin: (i32, i32),
    shape: &[Point; 4],
    hole: Rect,
    rgb: u32,
) {
    let mut cover = vec![0f32; width];
    for y in 0..height {
        cover.fill(0.0);
        for sub in 0..ROWS {
            let sy = origin.1 as f32 + y as f32 + (sub as f32 + 0.5) / ROWS as f32;
            // Where the outline crosses this thin row, and whether going up or down.
            let mut cross = [(0f32, 0i32); 4];
            let mut n = 0;
            for i in 0..4 {
                let (a, b) = (shape[i], shape[(i + 1) % 4]);
                if (a.1 <= sy) != (b.1 <= sy) {
                    let x = a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0);
                    cross[n] = (x - origin.0 as f32, if b.1 > a.1 { 1 } else { -1 });
                    n += 1;
                }
            }
            cross[..n].sort_by(|a, b| a.0.total_cmp(&b.0));
            // The shape can cross itself; everything enclosed is filled.
            let mut winding = 0;
            for i in 0..n.saturating_sub(1) {
                winding += cross[i].1;
                if winding != 0 {
                    span(&mut cover, cross[i].0, cross[i + 1].0);
                }
            }
        }
        let row = &mut pixels[y * stride..y * stride + width];
        for (px, c) in row.iter_mut().zip(&cover) {
            let a = (c / ROWS as f32 * 255.0 + 0.5).min(255.0) as u32;
            let part = |shift: u32| ((rgb >> shift & 0xff) * a + 127) / 255 << shift;
            *px = a << 24 | part(16) | part(8) | part(0);
        }
        let py = origin.1 + y as i32;
        if py >= hole.y as i32 && py < (hole.y + hole.h) as i32 {
            let l = (hole.x as i32 - origin.0).clamp(0, width as i32) as usize;
            let r = ((hole.x + hole.w) as i32 - origin.0).clamp(0, width as i32) as usize;
            row[l..r.max(l)].fill(0);
        }
    }
}

/// Add how much of each pixel lies between `from` and `to`.
fn span(cover: &mut [f32], from: f32, to: f32) {
    let max = cover.len() as f32;
    let (from, to) = (from.clamp(0.0, max), to.clamp(0.0, max));
    if to <= from {
        return;
    }
    let (first, last) = (from as usize, to as usize);
    if first == last {
        cover[first] += to - from;
        return;
    }
    cover[first] += 1.0 - from.fract();
    for c in &mut cover[first + 1..last] {
        *c += 1.0;
    }
    if last < cover.len() {
        cover[last] += to.fract();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NO_HOLE: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };

    fn draw(shape: &[Point; 4], hole: Rect) -> (Vec<u32>, usize) {
        let (l, t, r, b) = bounds(shape);
        let (w, h) = ((r - l) as usize, (b - t) as usize);
        let mut px = vec![0xdeadbeef; w * h];
        fill(&mut px, w, (w, h), (l, t), shape, hole, 0xbd93f9);
        (px, w)
    }

    #[test]
    fn whole_rectangle_is_solid() {
        let (px, w) = draw(
            &[(-5.0, 3.0), (11.0, 3.0), (11.0, 33.0), (-5.0, 33.0)],
            NO_HOLE,
        );
        assert_eq!((px.len(), w), (16 * 30, 16));
        assert!(px.iter().all(|&p| p == 0xffbd93f9));
    }

    #[test]
    fn area_is_right_and_colour_never_exceeds_opacity() {
        let (px, _) = draw(
            &[(10.2, 5.1), (200.7, 80.3), (190.0, 120.9), (3.3, 40.0)],
            NO_HOLE,
        );
        let area: f32 = px.iter().map(|p| (p >> 24) as f32 / 255.0).sum();
        let q = [
            (10.2f32, 5.1f32),
            (200.7, 80.3),
            (190.0, 120.9),
            (3.3, 40.0),
        ];
        let real: f32 = (0..4)
            .map(|i| q[i].0 * q[(i + 1) % 4].1 - q[(i + 1) % 4].0 * q[i].1)
            .sum::<f32>()
            / 2.0;
        assert!(
            (area - real.abs()).abs() < real.abs() * 0.01,
            "{area} {real}"
        );
        for p in px {
            let a = p >> 24;
            assert!((p >> 16 & 255) <= a && (p >> 8 & 255) <= a && (p & 255) <= a);
        }
    }

    #[test]
    fn hole_is_clear() {
        let hole = Rect {
            x: 4.0,
            y: 0.0,
            w: 4.0,
            h: 10.0,
        };
        let (px, w) = draw(&[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)], hole);
        assert!(px
            .chunks(w)
            .all(|r| r[4..8].iter().all(|&p| p == 0) && r[3] != 0 && r[8] != 0));
    }

    #[test]
    fn crossed_and_empty_shapes() {
        draw(
            &[(0.0, 0.0), (30.0, 30.0), (30.0, 0.0), (0.0, 30.0)],
            NO_HOLE,
        );
        draw(&[(5.0, 5.0); 4], NO_HOLE);
    }
}
