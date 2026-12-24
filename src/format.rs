//! The kinds of device a page can be shown for.

use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Device {
    #[default]
    Desktop,
    Tablet,
    Phone,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Format {
    pub device: Device,
    pub sideways: bool,
}

impl Device {
    pub const ALL: [Self; 3] = [Self::Desktop, Self::Tablet, Self::Phone];

    pub fn name(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Tablet => "tablet",
            Self::Phone => "phone",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|device| device.name() == name)
    }

    /// Phones and tablets are used with a finger.
    pub fn is_touch(self) -> bool {
        self != Self::Desktop
    }

    /// How sites are told what they are shown on. Both are devices with the same page
    /// engine as this browser; the desktop uses the engine's own identification.
    pub fn user_agent(self) -> &'static str {
        match self {
            Self::Desktop => "",
            Self::Tablet => {
                "Mozilla/5.0 (iPad; CPU OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1"
            }
            Self::Phone => {
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1"
            }
        }
    }
}

impl Format {
    /// The page size, or `None` to follow the window.
    pub fn size(self) -> Option<(i32, i32)> {
        let (width, height) = match self.device {
            Device::Desktop => return None,
            Device::Tablet => (820, 1180),
            Device::Phone => (390, 844),
        };
        Some(if self.sideways {
            (height, width)
        } else {
            (width, height)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_swaps_the_sides() {
        let phone = Device::Phone;
        let size = |sideways| {
            Format {
                device: phone,
                sideways,
            }
            .size()
        };
        assert_eq!(size(false), Some((390, 844)));
        assert_eq!(size(true), Some((844, 390)));
        assert_eq!(Format::default().size(), None);
    }

    #[test]
    fn names_are_understood() {
        for device in Device::ALL {
            assert_eq!(Device::parse(device.name()), Some(device));
        }
        assert_eq!(Device::parse("watch"), None);
    }
}
