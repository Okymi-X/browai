//! A picture or a film in the place of the camera, to try sites that use one.

use anyhow::{Context as _, Result, bail};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use serde_json::json;
use std::path::Path;

const SCRIPT: &str = include_str!("../page/scripts/camera.js");
/// Every page that may use the camera is given the file.
const LARGEST_FILM: u64 = 24 * 1024 * 1024;
/// As much as cameras of phones and computers deliver.
const LONGEST_SIDE: f64 = 1920.0;
const QUALITY: &str = "92";

pub struct Camera {
    pub name: String,
    kind: &'static str,
    /// In base64.
    data: String,
}

impl Camera {
    pub fn open(file: &Path) -> Result<Self> {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let mut head = Vec::new();
        let source = std::fs::File::open(file).with_context(|| format!("cannot open {name}"))?;
        std::io::Read::read_to_end(&mut std::io::Read::take(source, 12), &mut head)?;
        let (kind, content) = match film(&head) {
            Some(kind) => {
                if file.metadata()?.len() > LARGEST_FILM {
                    bail!(
                        "{name} is too large: a film for the camera can have {} MB",
                        LARGEST_FILM / 1024 / 1024
                    );
                }
                (kind, std::fs::read(file)?)
            }
            None => ("image/jpeg", picture(file, &name)?),
        };
        Ok(Self {
            name: name.into_owned(),
            kind,
            data: BASE64_STANDARD.encode(content),
        })
    }

    /// What has to run first in a page of this origin.
    pub fn script(&self, origin: &str) -> String {
        let given = json!({"origin": origin, "type": self.kind, "data": self.data});
        format!("({SCRIPT})({given});")
    }
}

/// What kind of film a file is, by how it begins.
fn film(head: &[u8]) -> Option<&'static str> {
    // Some kinds of pictures come in the same wrapping.
    let is_picture = |brand: &[u8]| matches!(brand, b"avif" | b"heic" | b"heix" | b"mif1");
    match head {
        [0x1a, 0x45, 0xdf, 0xa3, ..] => Some("video/webm"),
        [b'O', b'g', b'g', b'S', ..] => Some("video/ogg"),
        [_, _, _, _, b'f', b't', b'y', b'p', brand @ ..] if !is_picture(brand) => Some("video/mp4"),
        _ => None,
    }
}

/// Written anew, which leaves behind what else a photo says, such as where it was taken.
fn picture(file: &Path, name: &str) -> Result<Vec<u8>> {
    let read = Pixbuf::from_file(file)
        .with_context(|| format!("{name} is not a picture or a film that can be shown"))?;
    let upright = read.apply_embedded_orientation().unwrap_or(read);
    let (width, height) = (f64::from(upright.width()), f64::from(upright.height()));
    let scale = (LONGEST_SIDE / width.max(height)).min(1.0);
    #[allow(clippy::cast_possible_truncation)]
    let part = |side: f64| (side * scale).round().max(1.0) as i32;
    let shown = upright
        .scale_simple(part(width), part(height), InterpType::Bilinear)
        .context("there is no memory left for the picture")?;
    Ok(shown.save_to_bufferv("jpeg", &[("quality", QUALITY)])?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn films_are_known_by_their_beginning() {
        assert_eq!(film(b"\0\0\0\x20ftypisom"), Some("video/mp4"));
        assert_eq!(film(&[0x1a, 0x45, 0xdf, 0xa3, 1]), Some("video/webm"));
        assert_eq!(film(b"\0\0\0\x20ftypavif"), None);
        assert_eq!(film(b"\xff\xd8\xff\xe0"), None);
        assert_eq!(film(b""), None);
    }

    #[test]
    fn a_picture_is_made_to_fit_and_keeps_its_shape() {
        let file = std::env::temp_dir().join(format!("browai-camera-{}.png", std::process::id()));
        let large = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 2400, 1200);
        let large = large.expect("memory for a picture");
        large.fill(0x336699ff);
        large.savev(&file, "png", &[]).expect("a file");
        let camera = Camera::open(&file).expect("a picture");
        let _ = std::fs::remove_file(&file);
        let content = BASE64_STANDARD.decode(&camera.data).expect("base64");
        let shown = Pixbuf::from_read(std::io::Cursor::new(content)).expect("a picture");
        assert_eq!((shown.width(), shown.height()), (1920, 960));
        assert_eq!(camera.kind, "image/jpeg");
        assert!(
            camera
                .script("http://localhost")
                .contains(r#""origin":"http://localhost""#)
        );
    }
}
