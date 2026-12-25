//! What a page asks, in the words of the browser.

use crate::engine::web::Wish;
use gtk::glib::{prelude::*, translate::ToGlibPtr};
use webkit2gtk::{
    AuthenticationRequest, Credential, CredentialPersistence, DeviceInfoPermissionRequest,
    GeolocationPermissionRequest, MediaKeySystemPermissionRequest, NotificationPermissionRequest,
    PermissionRequest, PointerLockPermissionRequest, UserMediaPermissionRequest,
    UserMediaPermissionRequestExt, WebsiteDataAccessPermissionRequest,
    WebsiteDataAccessPermissionRequestExt,
};
use webkit2gtk_sys as ffi;

/// What a site wants to be allowed.
pub fn wish(request: &PermissionRequest) -> Wish {
    if let Some(media) = request.downcast_ref::<UserMediaPermissionRequest>() {
        return match (media.is_for_video_device(), media.is_for_audio_device()) {
            (true, true) => Wish::CameraAndMicrophone,
            (true, false) => Wish::Camera,
            (false, true) => Wish::Microphone,
            (false, false) => Wish::Screen,
        };
    }
    if let Some(data) = request.downcast_ref::<WebsiteDataAccessPermissionRequest>() {
        return Wish::Cookies(data.requesting_domain().unwrap_or_default().into());
    }
    if request.is::<PointerLockPermissionRequest>() {
        Wish::Pointer
    } else if request.is::<GeolocationPermissionRequest>() {
        Wish::Location
    } else if request.is::<NotificationPermissionRequest>() {
        Wish::Notifications
    } else if request.is::<DeviceInfoPermissionRequest>() {
        Wish::Devices
    } else if request.is::<MediaKeySystemPermissionRequest>() {
        Wish::ProtectedMedia
    } else {
        // Newer than the bindings.
        match request.type_().name() {
            "WebKitClipboardPermissionRequest" => Wish::Clipboard,
            "WebKitXRPermissionRequest" => Wish::VirtualReality,
            name => Wish::Other(name.to_owned()),
        }
    }
}

/// Answers a site that asks for a user name and password. The engine keeps them until it ends.
pub fn sign_in(request: &AuthenticationRequest, user: &str, password: &str) {
    let credential = Credential::new(user, password, CredentialPersistence::ForSession);
    let credential: *const ffi::WebKitCredential = credential.to_glib_none().0;
    // SAFETY: both pointers come from live wrappers and the call copies the credential.
    unsafe {
        ffi::webkit_authentication_request_authenticate(
            request.to_glib_none().0,
            credential.cast_mut(),
        );
    }
}
