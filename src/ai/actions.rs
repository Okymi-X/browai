//! What the AI can ask for. The comments here are the documentation the model reads.

use crate::settings::options::{PageOptions, Scope};
use schemars::JsonSchema;
use serde::Deserialize;

// What to return after the action. Twelve tools repeat this schema, so it stays short
// and the server instructions explain the values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Show {
    // Screenshot with numbered elements, and the list of elements.
    #[default]
    Image,
    // Only the list of elements.
    Text,
    // Only what happened.
    Brief,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct Place {
    /// The words on it or its label, such as "Send". No look is needed before; it may still be about to appear.
    #[serde(alias = "text")]
    pub name: Option<String>,
    /// Number of an element from the last look, read or find. It is scrolled into view when needed.
    #[serde(rename = "ref")]
    pub number: Option<u32>,
    /// Horizontal pixel in the latest image, for anything without a number. Use together with y.
    pub x: Option<f64>,
    /// Vertical pixel in the latest image.
    pub y: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Navigate {
    /// A web address, words to search the web for, or one of: back, forward, reload,
    /// hard_reload (without stored files), stop.
    pub to: String,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Look {
    /// Zoom: [x, y, width, height] in pixels of the latest image. Positions then refer to the zoomed image until the next look.
    pub region: Option<[f64; 4]>,
    /// Set to false for a clean screenshot without numbers.
    pub marks: Option<bool>,
    /// The whole page from top to bottom, in several pictures.
    #[serde(default)]
    pub whole: bool,
    /// The page as it is now on up to four screens next to each other, such as ["phone", "tablet", "desktop"]. Names of devices and sizes such as 1920x1080 work too.
    #[serde(default)]
    pub on: Vec<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Read {
    /// Character to start from, for long pages.
    #[serde(default)]
    pub offset: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Find {
    /// Words to look for in element names and page text. Case does not matter.
    pub text: String,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum MouseButton {
    #[default]
    Left,
    Middle,
    Right,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Click {
    #[serde(flatten)]
    pub place: Place,
    #[serde(default)]
    pub button: MouseButton,
    /// 2 for a double click, 3 for a triple click.
    pub count: Option<u32>,
    /// Keys held during the click: ctrl, shift, alt, meta.
    #[serde(default)]
    pub modifiers: Vec<String>,
    /// Keep the button down this long, for a long press.
    pub hold_ms: Option<u64>,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Hover {
    #[serde(flatten)]
    pub place: Place,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Drag {
    /// Places to go through with the button held down: start, optional points between, end. Works for sliders, maps, drawing and drag and drop. On a tablet or phone it is a swipe.
    pub path: Vec<Place>,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MouseAct {
    #[default]
    Move,
    /// Push the button down and keep holding it.
    Press,
    Release,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Mouse {
    /// The button stays down between calls, so you can press, move, look and only then release.
    #[serde(default, rename = "do")]
    pub act: MouseAct,
    /// Where to go first. Leave out to stay where the pointer is.
    #[serde(flatten)]
    pub place: Place,
    #[serde(default)]
    pub button: MouseButton,
    /// How long the way takes, up to 10. Slow for precise sliders and drawing, 0 to jump.
    pub seconds: Option<f64>,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    /// So that a person watching the window can follow.
    Shown,
    /// Saves up to half a second per action.
    Fast,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Scroll {
    #[serde(flatten)]
    pub place: Place,
    /// Pixels down; negative goes up. Defaults to most of one screen. Feeds that snap from item to item, such as short videos, need only 100 for the next one.
    pub down: Option<f64>,
    /// Pixels to the right; negative goes left.
    pub right: Option<f64>,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Type {
    /// Text to type. Dates, times, colors and sliders take their value, such as 2026-12-31 or #ff8800.
    pub text: String,
    /// The field to click first. Leave out to type where the focus is.
    #[serde(flatten)]
    pub place: Place,
    /// Replace the current content of the field instead of adding to it.
    #[serde(default)]
    pub replace: bool,
    /// Press Enter afterwards.
    #[serde(default)]
    pub submit: bool,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Press {
    /// A key or combination: Enter, Escape, ArrowDown, PageDown, F5, a, ctrl+a, ctrl+shift+z.
    pub keys: String,
    pub times: Option<u32>,
    /// Hold the key down this long, for games.
    pub hold_ms: Option<u64>,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Select {
    #[serde(flatten)]
    pub place: Place,
    /// Labels or values to choose.
    pub options: Vec<String>,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Answer {
    /// Accept or refuse: OK or Cancel, allow or deny, open or close.
    #[serde(default)]
    pub accept: bool,
    /// Text for an input dialog.
    pub text: Option<String>,
    /// User name for a sign-in box.
    pub user: Option<String>,
    /// Password for a sign-in box.
    pub password: Option<String>,
    /// Paths of files to upload when a file chooser is open.
    #[serde(default)]
    pub files: Vec<String>,
    /// Label to pick when a list of options is open.
    pub option: Option<String>,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TabAction {
    #[default]
    List,
    New,
    Switch,
    Close,
    /// Open the tab that was closed last.
    Reopen,
    /// Keep a tab in every space and across restarts.
    Pin,
    Unpin,
    /// Show a tab next to the current one, for the person.
    Split,
    Unsplit,
    /// Go to a named group of tabs, created when missing.
    Space,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Tabs {
    /// What to do with the tabs.
    #[serde(default, rename = "do")]
    pub act: TabAction,
    /// Tab number for switch, close, pin, unpin and split. Without it, close closes the tab in front.
    pub id: Option<u32>,
    /// Address or search words for a new tab, or the name of a space.
    pub to: Option<String>,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Shelf {
    /// Pages you visited, newest first.
    History,
    Bookmarks,
    /// Bookmark the current page.
    Keep,
    /// Remove the bookmark of the current page.
    Drop,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Library {
    pub what: Shelf,
    /// Only entries with this in their title or address.
    #[serde(default)]
    pub filter: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Wait {
    /// Wait until this text is on the page.
    pub text: Option<String>,
    /// With text: wait until it is gone instead.
    #[serde(default)]
    pub gone: bool,
    /// Without text: how long to wait. With text: the limit. At most 30.
    pub seconds: Option<f64>,
    #[serde(default)]
    pub show: Show,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Until {
    /// The time is over.
    #[default]
    Time,
    /// Something changed, in the page or in its picture.
    Change,
    /// Nothing changed for a second.
    Calm,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Watch {
    /// How long at most, up to 30. Normally 5.
    pub seconds: Option<f64>,
    /// When to stop earlier.
    #[serde(default)]
    pub until: Until,
    /// Also stop when this text is on the page.
    pub text: Option<String>,
    /// Only this part, as [x, y, width, height] in pixels of the latest image. Shows more detail.
    pub region: Option<[f64; 4]>,
    /// What to show of the page afterwards. Normally text, because the moments are an image already.
    pub show: Option<Show>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Evaluate {
    /// Body of an async JavaScript function that runs in the page. Use return to get a value back; await works.
    pub script: String,
    /// How long it may take: 30 if not given, at most 600.
    pub seconds: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// Console messages and script errors, from all tabs.
    Console,
    /// Requests of the current tab.
    Network,
    /// Headers and body of one response; needs id.
    Response,
    /// What happened on this page, when and why: your actions, requests, changes.
    Timeline,
    /// Faults of the current page, for people who build it: script errors, failed requests,
    /// sideways overflow, broken images, missing names, low contrast, small targets; at the
    /// widths of a phone, a tablet and the window, without loading the page again.
    Audit,
    Downloads,
    /// Memory used by the browser.
    Memory,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Inspect {
    pub what: Topic,
    /// Request number from the network list.
    pub id: Option<u32>,
    /// Only lines containing this text.
    pub filter: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveAs {
    /// The whole page as a document.
    Pdf,
    /// The whole page with its images in one file.
    Mhtml,
    /// The whole page as an image.
    Jpeg,
    /// The visible part as an image.
    View,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Save {
    pub format: SaveAs,
}

/// Without any field it lists the current settings.
#[derive(Debug, Default, Clone, PartialEq, Deserialize, JsonSchema)]
pub struct Settings {
    /// Which pages zoom, minimum_font, images, javascript, autoplay, style, block and refuse are for.
    #[serde(default, rename = "for")]
    pub scope: Scope,
    #[serde(flatten)]
    pub page: PageOptions,
    /// First forget what was set for those pages.
    #[serde(default)]
    pub reset: bool,
    /// Show pages as on this device: size, identification sent to sites, and touch instead of mouse.
    /// desktop, phone, foldable, tablet, or by name, such as iPhone 17 Pro, iPhone Duo, Galaxy S25,
    /// Galaxy Z Fold7, Pixel 10 or iPad mini. A wrong name is answered with all of them.
    pub device: Option<String>,
    /// Turn a device on its side.
    pub sideways: Option<bool>,
    /// Open a foldable phone, or close it.
    pub unfolded: Option<bool>,
    /// Exact page size as WxH, such as 1920x1080. "auto" goes back to the size of the device or window.
    pub size: Option<String>,
    /// Ask pages for their dark or light appearance.
    pub dark: Option<bool>,
    /// Languages to ask sites for, best first, such as ["fr-FR", "en"]. Remembered. Empty for those of the desktop.
    pub languages: Option<Vec<String>>,
    /// Browser identification sent to sites, to test how they respond. Empty restores the normal one.
    pub user_agent: Option<String>,
    /// Limit cookies of sites that follow people around. May break sign-ins through another site.
    pub tracking_protection: Option<bool>,
    /// How many tabs stay in memory; the others sleep. More is faster, less saves memory.
    pub awake_tabs: Option<usize>,
    /// A picture or film (jpg, png, mp4, webm) from the allowed folders that pages get in the
    /// place of the camera, to try what needs one. The real camera stays off, and sound that is
    /// asked for with it is silence. Pages of this computer get it; other sites only if the
    /// person allows it in the settings of the site. Load the page again after changing it.
    /// Until the browser closes; empty for none.
    pub camera: Option<String>,
    /// How fast your cursor moves in the window. In a hidden browser it is always fast.
    pub cursor: Option<Pace>,
    /// Forget cookies, storage and cache of all sites. This signs the person out everywhere.
    #[serde(default)]
    pub clear_data: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Handoff {
    /// What the person should do, shown to them in full. Start with that in one short sentence.
    /// If needed, explain after it, or list steps on lines of their own. At most 500 characters.
    pub reason: String,
    /// The person only has to pass a human check: control comes back by itself once it is passed.
    #[serde(default)]
    pub check: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SignIn {
    /// Which account, when several are saved for the site.
    pub account: Option<String>,
    #[serde(default)]
    pub show: Show,
}

/// One action. In a batch, "action" names the tool and the other fields are its arguments.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Navigate(Navigate),
    Look(Look),
    Read(Read),
    Find(Find),
    Click(Click),
    Hover(Hover),
    Drag(Drag),
    Mouse(Mouse),
    Scroll(Scroll),
    Type(Type),
    Press(Press),
    Select(Select),
    Answer(Answer),
    Tabs(Tabs),
    Library(Library),
    Wait(Wait),
    Watch(Watch),
    Evaluate(Evaluate),
    Inspect(Inspect),
    Save(Save),
    Settings(Settings),
    SignIn(SignIn),
    Handoff(Handoff),
}
