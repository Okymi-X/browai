//! The devices pages can be shown on. Every size is measured in real browsers or given by
//! the maker; docs/DESIGN.md names the sources. Where they disagree, a device is left out.

use anyhow::{Result, bail};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Phone,
    Foldable,
    Tablet,
}

/// Decides how a site is told what it is shown on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum System {
    IPhone,
    IPad,
    AndroidPhone,
    AndroidTablet,
}

/// The size of a page in the pixels pages count in: held as usual, and turned.
#[derive(Debug, PartialEq, Eq)]
pub struct Screen {
    pub usual: (i32, i32),
    pub turned: (i32, i32),
}

/// A device, and others whose pages have the same size.
#[derive(Debug, PartialEq, Eq)]
pub struct Model {
    pub kind: Kind,
    pub name: &'static str,
    pub same: &'static [&'static str],
    system: System,
    pub screen: Screen,
    /// The large one inside a foldable.
    pub inside: Option<Screen>,
}

/// A model under the name it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device {
    pub model: &'static Model,
    pub name: &'static str,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Phone, Self::Foldable, Self::Tablet];

    pub fn name(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::Foldable => "foldable",
            Self::Tablet => "tablet",
        }
    }

    /// What is meant when only the kind is named.
    pub fn standard(self) -> Device {
        let name = match self {
            // The size of the iPhones 12 to 14 as well, the most used one of all iPhones.
            Self::Phone => "iPhone 17e",
            Self::Foldable => "iPhone Duo",
            Self::Tablet => "iPad",
        };
        Device::find(name).expect("the standard device is in the list")
    }

    pub fn models(self) -> impl Iterator<Item = &'static Model> {
        MODELS.iter().filter(move |model| model.kind == self)
    }
}

impl Device {
    /// Finds a device by its name or by its kind. Spaces, capitals and the maker do not count.
    pub fn parse(name: &str) -> Result<Self> {
        let kind = Kind::ALL.into_iter().find(|kind| kind.name() == name);
        if let Some(device) = kind.map(Kind::standard).or_else(|| Self::find(name)) {
            return Ok(device);
        }
        let known: Vec<_> = MODELS.iter().flat_map(Model::names).collect();
        bail!(
            "there is no device {name:?}; use desktop, tablet, phone, foldable or one of: {}",
            known.join(", ")
        )
    }

    pub fn find(name: &str) -> Option<Self> {
        let wanted = plain(name);
        MODELS.iter().find_map(|model| {
            let name = model.names().find(|name| plain(name) == wanted)?;
            Some(Self { model, name })
        })
    }

    /// How sites are told what they are shown on.
    pub fn user_agent(self) -> &'static str {
        match self.model.system {
            System::IPhone => {
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.0 Mobile/15E148 Safari/604.1"
            }
            System::IPad => {
                "Mozilla/5.0 (iPad; CPU OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.0 Mobile/15E148 Safari/604.1"
            }
            // Chrome says no more than this on any Android device.
            System::AndroidPhone => {
                "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Mobile Safari/537.36"
            }
            System::AndroidTablet => {
                "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36"
            }
        }
    }
}

impl Model {
    pub fn device(&'static self) -> Device {
        Device {
            model: self,
            name: self.name,
        }
    }

    fn names(&self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.name).chain(self.same.iter().copied())
    }

    /// The other devices of this size in words, without the maker's name again.
    pub fn others(&self) -> String {
        let maker = self.name.split(' ').next().unwrap_or_default();
        let short = |name: &'static str| {
            let rest = name.strip_prefix(maker).map(str::trim_start);
            rest.filter(|rest| !rest.is_empty()).unwrap_or(name)
        };
        let names: Vec<_> = self.same.iter().map(|name| short(name)).collect();
        match names.split_last() {
            Some((last, [])) => (*last).to_owned(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            None => String::new(),
        }
    }
}

fn plain(name: &str) -> String {
    let name = name.to_lowercase();
    let name = ["apple ", "samsung ", "google "]
        .iter()
        .find_map(|maker| name.strip_prefix(maker))
        .unwrap_or(&name);
    name.split_whitespace().collect()
}

const fn screen(width: i32, height: i32) -> Screen {
    Screen {
        usual: (width, height),
        turned: (height, width),
    }
}

const fn model(
    kind: Kind,
    system: System,
    name: &'static str,
    same: &'static [&'static str],
    size: (i32, i32),
) -> Model {
    Model {
        kind,
        name,
        same,
        system,
        screen: screen(size.0, size.1),
        inside: None,
    }
}

const fn iphone(
    name: &'static str,
    same: &'static [&'static str],
    width: i32,
    height: i32,
) -> Model {
    model(Kind::Phone, System::IPhone, name, same, (width, height))
}

const fn android(
    name: &'static str,
    same: &'static [&'static str],
    width: i32,
    height: i32,
) -> Model {
    model(
        Kind::Phone,
        System::AndroidPhone,
        name,
        same,
        (width, height),
    )
}

const fn ipad(name: &'static str, same: &'static [&'static str], width: i32, height: i32) -> Model {
    model(Kind::Tablet, System::IPad, name, same, (width, height))
}

const fn galaxy_tab(
    name: &'static str,
    same: &'static [&'static str],
    width: i32,
    height: i32,
) -> Model {
    model(
        Kind::Tablet,
        System::AndroidTablet,
        name,
        same,
        (width, height),
    )
}

const fn foldable(
    system: System,
    name: &'static str,
    same: &'static [&'static str],
    screen: Screen,
    inside: Screen,
) -> Model {
    Model {
        kind: Kind::Foldable,
        name,
        same,
        system,
        screen,
        inside: Some(inside),
    }
}

/// In the order they are offered: what is sold now, then what is still in use.
static MODELS: [Model; 29] = [
    iphone(
        "iPhone 17 Pro",
        &["iPhone 17", "iPhone 16 Pro", "iPhone 18 Pro"],
        402,
        874,
    ),
    iphone(
        "iPhone 17 Pro Max",
        &["iPhone 16 Pro Max", "iPhone 18 Pro Max"],
        440,
        956,
    ),
    iphone("iPhone Air", &[], 420, 912),
    iphone(
        "iPhone 17e",
        &["iPhone 16e", "iPhone 14", "iPhone 13", "iPhone 12"],
        390,
        844,
    ),
    android("Galaxy S25", &["Galaxy S24", "Galaxy S26"], 360, 780),
    android(
        "Galaxy S25 Ultra",
        &["Galaxy S24 Ultra", "Galaxy A54"],
        384,
        832,
    ),
    android("Pixel 10", &["Pixel 9", "Pixel 9a"], 412, 924),
    android("Pixel 10 Pro", &["Pixel 9 Pro"], 427, 952),
    android("Pixel 10 Pro XL", &["Pixel 9 Pro XL"], 448, 997),
    iphone(
        "iPhone 16",
        &["iPhone 15", "iPhone 15 Pro", "iPhone 14 Pro"],
        393,
        852,
    ),
    iphone(
        "iPhone 16 Plus",
        &["iPhone 15 Plus", "iPhone 15 Pro Max"],
        430,
        932,
    ),
    iphone(
        "iPhone 13 mini",
        &["iPhone 12 mini", "iPhone 11 Pro", "iPhone X"],
        375,
        812,
    ),
    iphone("iPhone 11", &["iPhone XR", "iPhone 11 Pro Max"], 414, 896),
    iphone("iPhone SE", &["iPhone 8"], 375, 667),
    android("Pixel 8", &[], 412, 915),
    android("Redmi Note 13", &[], 393, 873),
    android("Moto G 2025", &[], 412, 917),
    // Safari keeps a column beside the page of the closed phone, and opened the phone is
    // held on its side.
    foldable(
        System::IPhone,
        "iPhone Duo",
        &[],
        Screen {
            usual: (382, 618),
            turned: (594, 406),
        },
        Screen {
            usual: (951, 620),
            turned: (669, 902),
        },
    ),
    foldable(
        System::AndroidPhone,
        "Galaxy Z Fold7",
        &[],
        screen(412, 960),
        screen(750, 832),
    ),
    foldable(
        System::AndroidPhone,
        "Pixel 9 Pro Fold",
        &[],
        screen(444, 995),
        screen(755, 783),
    ),
    ipad("iPad", &["iPad Air 11"], 820, 1180),
    ipad("iPad mini", &[], 756, 1158),
    ipad("iPad Air 13", &["iPad Pro 12.9"], 1024, 1366),
    ipad("iPad Pro 11", &[], 834, 1210),
    ipad("iPad Pro 13", &[], 1032, 1376),
    galaxy_tab("Galaxy Tab A9+", &[], 800, 1280),
    galaxy_tab("Galaxy Tab S10+", &[], 876, 1400),
    galaxy_tab("Galaxy Tab S11 Ultra", &["Galaxy Tab S10 Ultra"], 924, 1480),
    ipad("iPad 9", &["iPad 8", "iPad 7"], 810, 1080),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn devices_are_found_however_they_are_written() {
        for name in ["iPhone 16 Pro", "iphone 16 pro", "Apple iPhone16Pro"] {
            let device = Device::parse(name).unwrap();
            assert_eq!(device.name, "iPhone 16 Pro");
            assert_eq!(device.model.screen.usual, (402, 874));
        }
        assert_eq!(
            Device::parse("Samsung Galaxy S25").unwrap().name,
            "Galaxy S25"
        );
        for kind in Kind::ALL {
            let device = Device::parse(kind.name()).unwrap();
            assert_eq!(device.model.kind, kind);
        }
    }

    #[test]
    fn an_unknown_device_gets_the_whole_list() {
        let error = Device::parse("Nokia 3310").unwrap_err().to_string();
        assert!(error.contains("desktop") && error.contains("Galaxy Z Fold7"));
    }

    #[test]
    fn every_name_is_there_once() {
        let names: Vec<_> = MODELS.iter().flat_map(Model::names).map(plain).collect();
        let different: HashSet<_> = names.iter().collect();
        assert_eq!(names.len(), different.len());
    }

    #[test]
    fn others_are_named_short() {
        let others = |name| Device::find(name).unwrap().model.others();
        assert_eq!(others("iPhone 17 Pro"), "17, 16 Pro and 18 Pro");
        assert_eq!(others("iPhone SE"), "8");
        assert_eq!(others("iPhone Air"), "");
    }
}
