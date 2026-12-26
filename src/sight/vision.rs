//! Turns a captured page into the image the model sees, and image positions back into
//! page positions.

use anyhow::{Context as _, Result, bail};
use gtk::cairo::{Context, FontSlant, FontWeight, Format, ImageSurface};
use jpeg_encoder::{ColorType, Encoder};

/// The strictest limits among current vision models. Staying inside them means nobody
/// resizes the image after us, so its pixels can be used as click positions.
const MAX_EDGE: u32 = 1568;
const MAX_TOKENS: u32 = 1568;
const PATCH: u32 = 28;
const MAX_ENLARGEMENT: f64 = 3.0;
const JPEG_QUALITY: u8 = 82;

/// The violet of the logo means the AI, here as in the window.
const MARK_FILL: (f64, f64, f64) = (0.357, 0.176, 0.961);
const MARK_EDGE: (f64, f64, f64) = (1.0, 1.0, 1.0);
/// Behind the pictures of a strip.
const STRIP: (f64, f64, f64) = (0.098, 0.102, 0.137);
/// Longer side of a kept moment in pixels.
const STILL_EDGE: f64 = 760.0;
const LABEL_FONT: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// How one image relates to the page area it shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub area: Rect,
    pub image: (u32, u32),
}

pub struct Mark {
    pub id: u32,
    pub rect: Rect,
}

pub fn fits(width: u32, height: u32) -> bool {
    let patches = (width.div_ceil(PATCH), height.div_ceil(PATCH));
    patches.0 * PATCH <= MAX_EDGE
        && patches.1 * PATCH <= MAX_EDGE
        && patches.0 * patches.1 <= MAX_TOKENS
}

/// How high an image of this width can be at full size; 0 when it is too wide.
pub fn tallest(width: f64) -> f64 {
    let columns = (width.max(1.0) as u32).div_ceil(PATCH);
    let rows = (MAX_EDGE / PATCH).min(MAX_TOKENS / columns);
    let height = rows * PATCH;
    f64::from(if fits(columns * PATCH, height) {
        height
    } else {
        0
    })
}

impl View {
    /// Shows `area` as large as the limits allow, enlarging at most `enlarge` times.
    pub fn new(area: Rect, enlarge: f64) -> Self {
        let size = |scale: f64| {
            let side = |length: f64| (length * scale).round().max(1.0) as u32;
            (side(area.width), side(area.height))
        };
        let mut scale = enlarge.clamp(1.0, MAX_ENLARGEMENT);
        while !fits(size(scale).0, size(scale).1) {
            scale *= 0.99;
        }
        Self {
            area,
            image: size(scale),
        }
    }

    fn scale(&self) -> (f64, f64) {
        (
            f64::from(self.image.0) / self.area.width,
            f64::from(self.image.1) / self.area.height,
        )
    }

    pub fn to_page(&self, x: f64, y: f64) -> Result<(f64, f64)> {
        let (width, height) = self.image;
        let inside = (0.0..f64::from(width)).contains(&x) && (0.0..f64::from(height)).contains(&y);
        if !inside {
            bail!("{x},{y} is outside the {width}x{height} image");
        }
        let scale = self.scale();
        Ok((self.area.x + x / scale.0, self.area.y + y / scale.1))
    }

    pub fn to_image(&self, x: f64, y: f64) -> (f64, f64) {
        let scale = self.scale();
        ((x - self.area.x) * scale.0, (y - self.area.y) * scale.1)
    }
}

/// The part two areas share.
pub fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let width = (a.x + a.width).min(b.x + b.width) - x;
    let height = (a.y + a.height).min(b.y + b.height) - y;
    (width > 0.0 && height > 0.0).then_some(Rect {
        x,
        y,
        width,
        height,
    })
}

/// One moment of a page, kept small until the strip is drawn.
pub struct Still {
    /// Seconds since watching began.
    pub at: f64,
    /// What changed since the moment before, in page pixels.
    pub places: Vec<Rect>,
    picture: ImageSurface,
    area: Rect,
}

impl Still {
    pub fn take(
        capture: &ImageSurface,
        page_width: f64,
        area: Rect,
        at: f64,
        places: Vec<Rect>,
    ) -> Result<Self> {
        let scale = (STILL_EDGE / area.width.max(area.height)).min(1.0);
        let side = |length: f64| (length * scale).round().max(1.0) as u32;
        let view = View {
            area,
            image: (side(area.width), side(area.height)),
        };
        let picture = blank(view.image)?;
        draw_capture(&Context::new(&picture)?, capture, page_width, &view)?;
        Ok(Self {
            at,
            places,
            picture,
            area,
        })
    }
}

/// All moments in one image, in reading order, each with its time and its changes framed.
pub fn strip(stills: &[Still]) -> Result<Vec<u8>> {
    const GAP: f64 = 8.0;
    let first = stills.first().context("there is nothing to show")?;
    let (shape, count) = (first.area.height / first.area.width, stills.len());
    let layout = |columns: usize| {
        let rows = count.div_ceil(columns);
        let mut cell = STILL_EDGE;
        let size = |cell: f64| {
            let width = columns as f64 * (cell + GAP) + GAP;
            let height = rows as f64 * (cell * shape + LABEL_FONT + 2.0 * GAP) + GAP;
            (width.ceil() as u32, height.ceil() as u32)
        };
        while !fits(size(cell).0, size(cell).1) {
            cell *= 0.98;
        }
        (cell, columns, size(cell))
    };
    let (cell, columns, size) = (1..=count)
        .map(layout)
        .max_by(|one, other| one.0.total_cmp(&other.0))
        .context("there is nothing to show")?;
    let canvas = blank(size)?;
    let cr = Context::new(&canvas)?;
    set_color(&cr, STRIP);
    cr.paint()?;
    cr.select_font_face("monospace", FontSlant::Normal, FontWeight::Bold);
    cr.set_font_size(LABEL_FONT);
    for (index, still) in stills.iter().enumerate() {
        let (column, row) = ((index % columns) as f64, (index / columns) as f64);
        let left = GAP + column * (cell + GAP);
        let top = GAP + row * (cell * shape + LABEL_FONT + 2.0 * GAP);
        set_color(&cr, MARK_EDGE);
        cr.move_to(left, top + LABEL_FONT);
        cr.show_text(&format!("{}  {:.1}s", index + 1, still.at))?;
        cr.save()?;
        cr.translate(left, top + LABEL_FONT + GAP);
        let scale = cell / f64::from(still.picture.width());
        cr.save()?;
        cr.scale(scale, scale);
        cr.set_source_surface(&still.picture, 0.0, 0.0)?;
        cr.paint()?;
        cr.restore()?;
        let scale = cell / still.area.width;
        for place in &still.places {
            let (x, y) = (place.x - still.area.x, place.y - still.area.y);
            cr.rectangle(
                x * scale,
                y * scale,
                place.width * scale,
                place.height * scale,
            );
            outline(&cr)?;
        }
        cr.restore()?;
    }
    drop(cr);
    encode(canvas)
}

/// A page on one screen, for the row of them.
pub struct Screen {
    /// Empty when it has only a size.
    pub name: String,
    pub size: (i32, i32),
    pub picture: ImageSurface,
}

/// Screens next to each other, all at one scale, each with its name and size.
pub fn row(screens: &[Screen]) -> Result<Vec<u8>> {
    const GAP: f64 = 16.0;
    let widths: f64 = screens.iter().map(|one| f64::from(one.size.0)).sum();
    let highest = screens.iter().map(|one| one.size.1).max();
    let highest = f64::from(highest.context("there is nothing to show")?);
    let top = LABEL_FONT + 1.5 * GAP;
    let size = |scale: f64| {
        let width = widths * scale + (screens.len() + 1) as f64 * GAP;
        let height = highest * scale + top + GAP;
        (width.ceil() as u32, height.ceil() as u32)
    };
    let mut scale = 1.0;
    while !fits(size(scale).0, size(scale).1) {
        scale *= 0.99;
    }
    let canvas = blank(size(scale))?;
    let cr = Context::new(&canvas)?;
    set_color(&cr, STRIP);
    cr.paint()?;
    cr.select_font_face("sans-serif", FontSlant::Normal, FontWeight::Bold);
    cr.set_font_size(LABEL_FONT);
    let mut left = GAP;
    for one in screens {
        let (width, height) = (f64::from(one.size.0) * scale, f64::from(one.size.1) * scale);
        set_color(&cr, MARK_EDGE);
        cr.move_to(left, GAP + LABEL_FONT / 2.0);
        let label = format!("{}  {}x{}", one.name, one.size.0, one.size.1);
        cr.show_text(label.trim_start())?;
        cr.save()?;
        cr.translate(left, top);
        cr.rectangle(0.0, 0.0, width, height);
        cr.clip();
        let shown = width / f64::from(one.picture.width());
        cr.scale(shown, shown);
        cr.set_source_surface(&one.picture, 0.0, 0.0)?;
        cr.paint()?;
        cr.restore()?;
        left += width + GAP;
    }
    drop(cr);
    encode(canvas)
}

fn blank((width, height): (u32, u32)) -> Result<ImageSurface> {
    let canvas = ImageSurface::create(Format::Rgb24, width as i32, height as i32)?;
    let cr = Context::new(&canvas)?;
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.paint()?;
    drop(cr);
    Ok(canvas)
}

/// A violet line with a white edge along the current path, seen on any background.
fn outline(cr: &Context) -> Result<()> {
    set_color(cr, MARK_EDGE);
    cr.set_line_width(2.5);
    cr.stroke_preserve()?;
    set_color(cr, MARK_FILL);
    cr.set_line_width(1.2);
    cr.stroke()?;
    Ok(())
}

fn encode(mut canvas: ImageSurface) -> Result<Vec<u8>> {
    canvas.flush();
    let (width, height) = (canvas.width() as u16, canvas.height() as u16);
    let pixels = canvas.data().context("the image is still in use")?;
    let mut jpeg = Vec::new();
    Encoder::new(&mut jpeg, JPEG_QUALITY).encode(&pixels, width, height, ColorType::Bgra)?;
    Ok(jpeg)
}

/// Draws the page capture, the marks and the pointer, and encodes the result.
pub fn render(
    capture: &ImageSurface,
    page_width: f64,
    view: &View,
    marks: &[Mark],
    pointer: Option<(f64, f64)>,
) -> Result<Vec<u8>> {
    let canvas = blank(view.image)?;
    {
        let cr = Context::new(&canvas)?;
        draw_capture(&cr, capture, page_width, view)?;
        for mark in marks {
            draw_mark(&cr, view, mark)?;
        }
        if let Some((x, y)) = pointer {
            draw_pointer(&cr, view.to_image(x, y))?;
        }
    }
    encode(canvas)
}

fn draw_capture(cr: &Context, capture: &ImageSurface, page_width: f64, view: &View) -> Result<()> {
    let density = f64::from(capture.width()) / page_width;
    let scale = view.scale();
    cr.save()?;
    cr.scale(scale.0 / density, scale.1 / density);
    cr.set_source_surface(capture, -view.area.x * density, -view.area.y * density)?;
    cr.paint()?;
    cr.restore()?;
    Ok(())
}

fn draw_mark(cr: &Context, view: &View, mark: &Mark) -> Result<()> {
    let (x, y) = view.to_image(mark.rect.x, mark.rect.y);
    let scale = view.scale();
    let (width, height) = (mark.rect.width * scale.0, mark.rect.height * scale.1);
    let (image_width, image_height) = (f64::from(view.image.0), f64::from(view.image.1));
    if x >= image_width || y >= image_height || x + width <= 0.0 || y + height <= 0.0 {
        return Ok(());
    }
    // Just outside, so that the frame does not cover the first and last letter.
    cr.rectangle(
        x.round() - 0.5,
        y.round() - 0.5,
        width.round() + 1.0,
        height.round() + 1.0,
    );
    outline(cr)?;

    let text = mark.id.to_string();
    cr.select_font_face("monospace", FontSlant::Normal, FontWeight::Bold);
    cr.set_font_size(LABEL_FONT);
    let label = (cr.text_extents(&text)?.x_advance() + 4.0, LABEL_FONT + 1.0);
    let left = x.clamp(0.0, (image_width - label.0).max(0.0)).round();
    let above = y - label.1;
    let top = if above >= 0.0 { above } else { y.max(0.0) }.round();
    cr.rectangle(left, top, label.0, label.1);
    set_color(cr, MARK_FILL);
    cr.fill()?;
    set_color(cr, MARK_EDGE);
    cr.move_to(left + 2.0, top + label.1 - 2.5);
    cr.show_text(&text)?;
    Ok(())
}

fn draw_pointer(cr: &Context, (x, y): (f64, f64)) -> Result<()> {
    for (color, width) in [(MARK_EDGE, 4.0), (MARK_FILL, 2.0)] {
        // Otherwise a line connects the ring to whatever was drawn before.
        cr.new_path();
        cr.arc(x, y, 7.0, 0.0, std::f64::consts::TAU);
        set_color(cr, color);
        cr.set_line_width(width);
        cr.stroke()?;
    }
    Ok(())
}

fn set_color(cr: &Context, (red, green, blue): (f64, f64, f64)) {
    cr.set_source_rgb(red, green, blue);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(width: f64, height: f64) -> Rect {
        Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        }
    }

    #[test]
    fn a_common_page_size_is_not_resized() {
        assert_eq!(View::new(area(1280.0, 800.0), 1.0).image, (1280, 800));
    }

    #[test]
    fn narrow_images_may_be_higher() {
        for width in [390.0, 681.0, 1280.0] {
            let height = tallest(width);
            assert!(fits(width as u32, height as u32) && height >= 900.0);
        }
        assert_eq!(tallest(2000.0), 0.0);
    }

    #[test]
    fn large_pages_shrink_and_positions_map_back() {
        let view = View::new(area(1920.0, 1100.0), 1.0);
        assert!(fits(view.image.0, view.image.1) && view.image.0 > 1300);
        let (x, y) = view.to_image(960.0, 550.0);
        let (px, py) = view.to_page(x, y).unwrap();
        assert!((px - 960.0).abs() < 1.0 && (py - 550.0).abs() < 1.0);
    }

    #[test]
    fn a_region_is_enlarged_and_maps_to_its_place_on_the_page() {
        let region = Rect {
            x: 100.0,
            y: 200.0,
            width: 300.0,
            height: 100.0,
        };
        let view = View::new(region, 3.0);
        assert_eq!(view.image, (900, 300));
        assert_eq!(view.to_page(450.0, 150.0).unwrap(), (250.0, 250.0));
        assert!(view.to_page(900.0, 10.0).is_err());
    }

    #[test]
    fn renders_a_jpeg_with_marks() {
        let capture = ImageSurface::create(Format::ARgb32, 200, 100).unwrap();
        let view = View::new(area(200.0, 100.0), 1.0);
        let marks = [Mark {
            id: 12,
            rect: Rect {
                x: 50.0,
                y: 40.0,
                width: 60.0,
                height: 20.0,
            },
        }];
        let plain = render(&capture, 200.0, &view, &[], None).unwrap();
        let marked = render(&capture, 200.0, &view, &marks, Some((10.0, 10.0))).unwrap();
        assert_eq!(&marked[..2], [0xFF, 0xD8]);
        assert!(marked.len() > plain.len());
    }
}
