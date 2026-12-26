//! WebView2, the web engine that is part of Windows, under the names the engine has on Linux.
//! It only draws pages. The window, cards, menus, questions and downloads are Browai's own.

// The type of a hook says what it is told, which a name for each would only hide.
#![allow(clippy::type_complexity)]

#[macro_use]
mod calls;

mod asking;
mod channel;
mod context;
mod doing;
mod download;
mod failing;
mod faults;
mod filter;
mod finding;
mod first;
mod history;
mod icon;
mod input;
mod inspector;
mod keys;
mod loading;
mod menu;
mod over;
mod permission;
mod picture;
mod policy;
mod protocol;
mod scale;
mod settings;
mod start;
mod traffic;
mod view;

pub use asking::{
    AuthenticationRequest, FileChooserRequest, OptionMenu, ScriptDialog, ScriptDialogType, sign_in,
};
pub use channel::{Reply, UserContentManager, open_channel};
pub use context::{TlsCertificate, WebContext, WebsiteDataManager, WebsiteDataTypes, show_dark};
pub use doing::{
    PrintOperation, is_public_suffix, let_person_in, on_console, on_focus, print_to, run_script,
    save_page,
};
pub use download::Download;
pub use failing::on_silence;
pub use filter::{Filter, set_filter};
pub use finding::{FindController, FindOptions};
pub use first::FirstScript;
pub use history::WebViewSessionState;
pub use input::notch_length;
pub use inspector::{WebInspector, WebViewBase};
pub use keys::on_shortcut;
pub use over::{float_over_pages, lie_over_pages, redraw};
pub use permission::{PermissionRequest, wish};
pub use policy::{
    AutoplayPolicy, NavigationAction, NavigationPolicyDecision, NavigationType, PolicyDecision,
    PolicyDecisionType, ResponsePolicyDecision, WebsitePolicies,
};
pub use scale::{density, scale};
pub use settings::{
    Settings, UserContentInjectedFrames, UserStyleLevel, UserStyleSheet, be_touched, new_settings,
    point_by_finger,
};
pub use start::{can_call, prepare, web_context};
pub use traffic::{
    NetworkError, PluginError, PolicyError, URIRequest, URIResponse, WebResource, lag,
};
pub use view::{
    LoadEvent, MediaCaptureState, SnapshotOptions, SnapshotRegion, WebView, WebViewExt, handle,
};

/// Whether the tools for developers leave room for buttons in their upper right corner.
pub const TOOLS_LEAVE_CORNER: bool = false;

/// Whether the engine lets pages use the passkeys of the system: those of Windows Hello, of
/// security keys and of phones. Windows asks the person itself.
pub const HAS_PASSKEYS: bool = true;

/// On Linux the calls of an engine type are in a trait beside it. Here they are the type's own,
/// and only the names have to be there.
macro_rules! no_extra_calls {
    ($($name:ident)*) => { $(pub trait $name {})* };
}
no_extra_calls! {
    AuthenticationRequestExt BackForwardListExt BackForwardListItemExt DownloadExt
    FileChooserRequestExt FindControllerExt NavigationPolicyDecisionExt OptionMenuExt
    PermissionRequestExt PolicyDecisionExt PrintOperationExt ResponsePolicyDecisionExt
    SettingsExt URIRequestExt URIResponseExt UserContentManagerExt WebContextExt WebInspectorExt
    WebResourceExt WebsiteDataManagerExt WebsiteDataManagerExtManual
}
