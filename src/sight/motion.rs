//! Compares captures of a page, to find the places where the picture itself changed.

use crate::sight::vision::Rect;
use anyhow::Result;
use gtk::cairo::ImageSurface;

/// Side of one compared cell in page pixels.
const CELL: f64 = 16.0;
/// Mean difference per colour channel from which a cell counts as changed.
const DIFFERENT: f64 = 5.0;
/// Fewer cells are a text cursor or a tick of a clock.
const FEWEST: usize = 3;
const PLACES: usize = 4;

/// The mean colour of every cell of a capture.
#[derive(Clone)]
pub struct Grid {
    columns: usize,
    rows: usize,
    colors: Vec<[f64; 3]>,
}

impl Grid {
    pub fn of(capture: &ImageSurface, page_width: f64) -> Result<Self> {
        const STEP: usize = 2;
        let (width, height) = (capture.width() as usize, capture.height() as usize);
        let (stride, side) = (
            capture.stride() as usize,
            CELL * f64::from(capture.width()) / page_width.max(1.0),
        );
        let (columns, rows) = (
            (width as f64 / side).ceil().max(1.0) as usize,
            (height as f64 / side).ceil().max(1.0) as usize,
        );
        let mut sums = vec![([0.0; 3], 0.0); columns * rows];
        capture.with_data(|data| {
            for y in (0..height).step_by(STEP) {
                let row = (y as f64 / side) as usize * columns;
                for x in (0..width).step_by(STEP) {
                    let at = y * stride + x * 4;
                    let (sum, count) = &mut sums[row + (x as f64 / side) as usize];
                    for (channel, total) in sum.iter_mut().enumerate() {
                        *total += f64::from(data[at + channel]);
                    }
                    *count += 1.0;
                }
            }
        })?;
        let mean = |(sum, count): ([f64; 3], f64)| sum.map(|total| total / f64::max(count, 1.0));
        Ok(Self {
            columns,
            rows,
            colors: sums.into_iter().map(mean).collect(),
        })
    }

    /// The largest places that differ, in page pixels. A page of another size differs
    /// everywhere.
    pub fn changes(&self, before: &Self) -> Vec<Rect> {
        if (self.columns, self.rows) != (before.columns, before.rows) {
            return vec![self.area(0, 0, self.columns - 1, self.rows - 1)];
        }
        let differs = |(one, other): (&[f64; 3], &[f64; 3])| {
            let sum: f64 = one.iter().zip(other).map(|(a, b)| (a - b).abs()).sum();
            sum / 3.0 >= DIFFERENT
        };
        let mut open: Vec<bool> = self
            .colors
            .iter()
            .zip(&before.colors)
            .map(differs)
            .collect();
        let mut places = Vec::new();
        for start in 0..open.len() {
            if open[start] {
                places.push(self.region(&mut open, start));
            }
        }
        places.retain(|(count, _)| *count >= FEWEST);
        places.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
        places.truncate(PLACES);
        places.into_iter().map(|(_, area)| area).collect()
    }

    /// Takes one connected group of cells out of `open`; a gap of one cell connects too.
    fn region(&self, open: &mut [bool], start: usize) -> (usize, Rect) {
        const REACH: usize = 2;
        let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
        let (mut count, mut waiting) = (0, vec![start]);
        open[start] = false;
        while let Some(cell) = waiting.pop() {
            let (x, y) = (cell % self.columns, cell / self.columns);
            count += 1;
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
            for near_y in y.saturating_sub(REACH)..=(y + REACH).min(self.rows - 1) {
                for near_x in x.saturating_sub(REACH)..=(x + REACH).min(self.columns - 1) {
                    let near = near_y * self.columns + near_x;
                    if std::mem::take(&mut open[near]) {
                        waiting.push(near);
                    }
                }
            }
        }
        (count, self.area(left, top, right, bottom))
    }

    fn area(&self, left: usize, top: usize, right: usize, bottom: usize) -> Rect {
        Rect {
            x: left as f64 * CELL,
            y: top as f64 * CELL,
            width: (right + 1 - left) as f64 * CELL,
            height: (bottom + 1 - top) as f64 * CELL,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::cairo::{Context, Format};

    fn grid(boxes: &[[f64; 4]]) -> Grid {
        let surface = ImageSurface::create(Format::Rgb24, 320, 160).unwrap();
        let cr = Context::new(&surface).unwrap();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.paint().unwrap();
        cr.set_source_rgb(0.8, 0.1, 0.1);
        for [x, y, width, height] in boxes {
            cr.rectangle(*x, *y, *width, *height);
            cr.fill().unwrap();
        }
        drop(cr);
        surface.flush();
        Grid::of(&surface, 320.0).unwrap()
    }

    #[test]
    fn finds_where_the_picture_changed() {
        let empty = grid(&[]);
        assert!(empty.changes(&empty).is_empty());
        let places = grid(&[[32.0, 32.0, 64.0, 48.0], [256.0, 112.0, 48.0, 32.0]]).changes(&empty);
        let expected = [[32.0, 32.0, 64.0, 48.0], [256.0, 112.0, 48.0, 32.0]];
        let found: Vec<_> = places
            .iter()
            .map(|r| [r.x, r.y, r.width, r.height])
            .collect();
        assert_eq!(found, expected);
        // A text cursor is not a change worth telling.
        assert!(grid(&[[40.0, 40.0, 2.0, 16.0]]).changes(&empty).is_empty());
    }
}
