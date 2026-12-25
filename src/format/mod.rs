//! What pages are shown on, and how large they are on the screen then.

pub mod devices;

use anyhow::Result;
use devices::{Device, Kind, Screen};

/// Nothing chosen is the desktop, whose pages follow the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Format {
    pub device: Option<Device>,
    pub sideways: bool,
    /// Only of a foldable.
    pub unfolded: bool,
}

/// In the pixels pages count in. Without a height the page is as high as there is room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageSize {
    pub width: i32,
    pub height: Option<i32>,
}

/// How a page appears: its size on the screen and how much larger that is than its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub size: (i32, i32),
    pub scale: f64,
}

impl Format {
    /// Understands "desktop", a kind of device or the name of one.
    pub fn parse(name: &str) -> Result<Option<Device>> {
        if name.eq_ignore_ascii_case("desktop") {
            return Ok(None);
        }
        Device::parse(name).map(Some)
    }

    /// Another device in the same position.
    pub fn on(self, device: Option<Device>) -> Self {
        Self { device, ..self }
    }

    pub fn kind(self) -> Option<Kind> {
        self.device.map(|device| device.model.kind)
    }

    /// Phones and tablets are used with a finger.
    pub fn is_touch(self) -> bool {
        self.device.is_some()
    }

    pub fn folds(self) -> bool {
        self.device
            .is_some_and(|device| device.model.inside.is_some())
    }

    /// Empty for the engine's own identification.
    pub fn user_agent(self) -> &'static str {
        self.device.map_or("", Device::user_agent)
    }

    /// The size of the page, or `None` to follow the window.
    pub fn size(self) -> Option<PageSize> {
        let model = self.device?.model;
        let inside = model.inside.as_ref().filter(|_| self.unfolded);
        let Screen { usual, turned } = inside.unwrap_or(&model.screen);
        let (width, height) = *if self.sideways { turned } else { usual };
        Some(PageSize::exact((width, height)))
    }

    /// In words, such as "iPhone Duo, unfolded, on its side".
    pub fn describe(self) -> String {
        let name = self.device.map_or("desktop", |device| device.name);
        let mut text = name.to_owned();
        if self.folds() {
            text.push_str(if self.unfolded {
                ", unfolded"
            } else {
                ", folded"
            });
        }
        if self.is_touch() && self.sideways {
            text.push_str(", on its side");
        }
        text
    }
}

impl PageSize {
    pub fn exact((width, height): (i32, i32)) -> Self {
        Self {
            width,
            height: Some(height),
        }
    }

    /// The page always gets its width. Where the window has no room for it, it is shown
    /// smaller, and if it is to be seen `whole`, also for its height. All in points, of
    /// which each takes `density` pixels.
    pub fn placed(self, zoom: f64, room: (i32, i32), density: f64, whole: bool) -> Placed {
        let width = f64::from(self.width);
        let mut scale = zoom.min(f64::from(room.0) / width);
        if let Some(height) = self.height.filter(|_| whole) {
            scale = scale.min(f64::from(room.1) / f64::from(height));
        }
        // Down, so that the height still has room; almost whole counts as whole.
        let shown = (width * scale + 1e-6).floor().max(1.0);
        let drawn = (shown * density).ceil() / density;
        if drawn != width * scale {
            // Exact for whole pixels of the screen. The engine cuts off fractions, so the
            // page must not count a trace less than its width.
            scale = drawn / (width + 0.01);
        }
        let height = self.height.map_or(room.1, |height| {
            let shown = (f64::from(height) * scale).round() as i32;
            shown.min(room.1)
        });
        Placed {
            size: (shown as i32, height),
            scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(name: &str, sideways: bool, unfolded: bool) -> (i32, i32) {
        let format = Format {
            device: Format::parse(name).unwrap(),
            sideways,
            unfolded,
        };
        let size = format.size().unwrap();
        (size.width, size.height.unwrap())
    }

    #[test]
    fn devices_turn_and_unfold() {
        assert_eq!(size("phone", false, false), (390, 844));
        assert_eq!(size("phone", true, false), (844, 390));
        // Only a foldable unfolds.
        assert_eq!(size("phone", false, true), (390, 844));
        assert_eq!(size("iPhone Duo", false, false), (382, 618));
        assert_eq!(size("iPhone Duo", false, true), (951, 620));
        assert_eq!(size("iPhone Duo", true, true), (669, 902));
        assert_eq!(Format::parse("desktop").unwrap(), None);
        assert_eq!(Format::default().size(), None);
    }

    #[test]
    fn a_format_is_told_in_words() {
        let mut format = Format {
            device: Format::parse("iPhone Duo").unwrap(),
            sideways: true,
            unfolded: true,
        };
        assert_eq!(format.describe(), "iPhone Duo, unfolded, on its side");
        format.device = Format::parse("Pixel 9").unwrap();
        assert_eq!(format.describe(), "Pixel 9, on its side");
        assert_eq!(format.on(None).describe(), "desktop");
    }

    #[test]
    fn a_page_keeps_its_width_in_a_small_window() {
        for (width, height) in [(390, 844), (951, 620), (1376, 1032), (1440, 900)] {
            for room in [(1600, 1500), (826, 659), (411, 300)] {
                for (zoom, density, whole) in [
                    (1.0, 1.0, true),
                    (1.0, 1.5, false),
                    (1.5, 1.25, true),
                    (1.0, 1.75, true),
                ] {
                    let page = PageSize::exact((width, height));
                    let placed = page.placed(zoom, room, density, whole);
                    assert!(placed.size.0 <= room.0 && placed.size.1 <= room.1);
                    let pixels = (f64::from(placed.size.0) * density).ceil();
                    let seen = pixels / density / placed.scale;
                    assert_eq!(seen as i32, width);
                    if whole {
                        let seen = f64::from(placed.size.1) / placed.scale;
                        assert!((seen - f64::from(height)).abs() < 2.0, "{seen}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_page_with_room_has_its_own_size() {
        let page = PageSize::exact((390, 844));
        let placed = page.placed(1.0, (1000, 900), 1.0, true);
        assert_eq!(placed.size, (390, 844));
        assert!((placed.scale - 1.0).abs() < 1e-3);
        // Cut off at the bottom instead of smaller.
        assert_eq!(page.placed(1.0, (1000, 500), 1.5, false).size, (390, 500));
        let wide = PageSize {
            width: 1440,
            height: None,
        };
        assert_eq!(wide.placed(1.0, (720, 500), 1.0, true).size, (720, 500));
    }
}
