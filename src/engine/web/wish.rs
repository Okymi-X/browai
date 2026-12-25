//! What a site can ask to be allowed.

use crate::settings::options::Permission;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    /// To hold the mouse pointer, as games do.
    Pointer,
    Screen,
    Camera,
    Microphone,
    CameraAndMicrophone,
    /// To know which of these there are.
    Devices,
    Location,
    Notifications,
    /// Another site inside this one wants its cookies.
    Cookies(String),
    ProtectedMedia,
    Clipboard,
    VirtualReality,
    /// Newer than this list.
    Other(String),
}

impl Wish {
    /// What the settings call it.
    pub fn kinds(&self) -> Vec<Permission> {
        use Permission::{Camera, Location, Microphone, Notifications};
        match self {
            Self::Camera => vec![Camera],
            Self::Microphone => vec![Microphone],
            Self::CameraAndMicrophone | Self::Devices => vec![Camera, Microphone],
            Self::Location => vec![Location],
            Self::Notifications => vec![Notifications],
            _ => vec![],
        }
    }

    /// The words after "wants".
    pub fn words(&self) -> String {
        let words = match self {
            Self::Pointer => "to hold the mouse pointer",
            Self::Screen => "to see your screen",
            Self::Camera => "to use the camera",
            Self::Microphone => "to use the microphone",
            Self::CameraAndMicrophone => "to use the camera and the microphone",
            Self::Devices => "to know which cameras and microphones there are",
            Self::Location => "to know your location",
            Self::Notifications => "to show notifications",
            Self::Cookies(other) => {
                return format!("to let {other} recognise you here by its cookies");
            }
            Self::ProtectedMedia => "to play protected media",
            Self::Clipboard => "to read what you have copied",
            Self::VirtualReality => "to use devices for virtual reality",
            Self::Other(name) => return format!("a permission ({name})"),
        };
        words.to_owned()
    }

    /// Whether it would let the site see or hear the person.
    pub fn is_for_the_person(&self) -> bool {
        matches!(
            self,
            Self::Screen | Self::Camera | Self::Microphone | Self::CameraAndMicrophone
        )
    }
}
