//! The menu of a page: only what is useful here, in the words and the look of the browser.

use super::calls::{text, tried, value};
use super::policy;
use super::view::{Core, WebView};
use gtk::gdk;
use gtk::prelude::*;
use std::rc::Rc;
use webview2_com::ContextMenuRequestedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{Interface, Result};

/// What the engine offers under these names, and what it is called here.
const KNOWN: [(&str, &str); 21] = [
    ("back", "Back"),
    ("forward", "Forward"),
    ("reload", "Reload"),
    ("undo", "Undo"),
    ("redo", "Redo"),
    ("cut", "Cut"),
    ("copy", "Copy"),
    ("paste", "Paste"),
    ("pasteAndMatchStyle", "Paste without style"),
    ("selectAll", "Select all"),
    ("copyLinkLocation", "Copy link"),
    ("saveLinkAs", "Save link"),
    ("copyImage", "Copy picture"),
    ("copyImageLocation", "Copy address of picture"),
    ("saveImageAs", "Save picture"),
    ("saveMediaAs", "Save"),
    ("copyVideoFrame", "Copy this picture of the video"),
    ("loop", "Play again and again"),
    ("showAllControls", "Show controls"),
    ("print", "Print"),
    ("inspectElement", "Inspect"),
];

/// Answers the engine once, when the menu is gone.
struct Asked {
    asked: ICoreWebView2ContextMenuRequestedEventArgs,
    waits: ICoreWebView2Deferral,
}

impl Drop for Asked {
    fn drop(&mut self) {
        tried(com!(self.waits.Complete()), "close a menu");
    }
}

pub fn connect(view: &WebView, core: &Core) -> Result<()> {
    let page = view.downgrade();
    let opens = ContextMenuRequestedEventHandler::create(Box::new(move |_, asked| {
        match page.upgrade().zip(asked) {
            Some((view, asked)) => open(&view, asked),
            None => Ok(()),
        }
    }));
    let mut token = 0;
    let engine = core.view.cast::<ICoreWebView2_11>()?;
    com!(engine.add_ContextMenuRequested(&opens, &mut token))
}

fn open(view: &WebView, asked: ICoreWebView2ContextMenuRequestedEventArgs) -> Result<()> {
    com!(asked.SetHandled(true))?;
    let all = view.told().menu.all();
    if all.iter().any(|told| told(view, (), (), ())) {
        return Ok(());
    }
    let mut place = windows::Win32::Foundation::POINT::default();
    com!(asked.Location(&mut place))?;
    let items = com!(asked.MenuItems())?;
    let target = com!(asked.ContextMenuTarget())?;
    let waits = com!(asked.GetDeferral())?;
    let menu = gtk::Menu::new();
    if value(|has| com!(target.HasLinkUri(has))).as_bool() {
        let address = text(|address| com!(target.LinkUri(address)));
        let (item, page) = (
            gtk::MenuItem::with_label("Open link in new tab"),
            view.downgrade(),
        );
        item.connect_activate(move |_| {
            if let Some(view) = page.upgrade() {
                policy::behind(&view, &address);
            }
        });
        menu.append(&item);
    }
    let asked = Rc::new(Asked { asked, waits });
    fill(&menu, &items, &asked)?;
    show(&menu, view, asked, (place.x, place.y));
    Ok(())
}

fn fill(
    menu: &gtk::Menu,
    items: &ICoreWebView2ContextMenuItemCollection,
    asked: &Rc<Asked>,
) -> Result<()> {
    let mut wants_line = false;
    for index in 0..value(|count| com!(items.Count(count))) {
        let item = com!(items.GetValueAtIndex(index))?;
        let kind = value(|kind| com!(item.Kind(kind)));
        if kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR {
            wants_line = !menu.children().is_empty();
            continue;
        }
        let name = text(|name| com!(item.Name(name)));
        let Some((_, label)) = KNOWN.iter().find(|(known, _)| *known == name) else {
            continue;
        };
        if std::mem::take(&mut wants_line) {
            menu.append(&gtk::SeparatorMenuItem::new());
        }
        let command = value(|command| com!(item.CommandId(command)));
        let is_check = kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_CHECK_BOX;
        let line = if is_check {
            let line = gtk::CheckMenuItem::with_label(label);
            line.set_active(value(|is| com!(item.IsChecked(is))).as_bool());
            line.upcast::<gtk::MenuItem>()
        } else {
            gtk::MenuItem::with_label(label)
        };
        line.set_sensitive(value(|is| com!(item.IsEnabled(is))).as_bool());
        let asked = asked.clone();
        line.connect_activate(move |_| {
            tried(com!(asked.asked.SetSelectedCommandId(command)), "do that");
        });
        menu.append(&line);
    }
    Ok(())
}

fn show(menu: &gtk::Menu, view: &WebView, asked: Rc<Asked>, (x, y): (i32, i32)) {
    menu.set_attach_widget(Some(view));
    menu.connect_hide(move |menu| {
        let _ = &asked;
        let menu = menu.clone();
        // What was chosen is told after the menu is gone, and its lines hold the question.
        gtk::glib::idle_add_local_once(move || menu.detach());
    });
    menu.show_all();
    if let Some(window) = view.window() {
        let pixel = |point: i32| (f64::from(point) * super::scale::scale()) as i32;
        let at = gdk::Rectangle::new(pixel(x), pixel(y), 1, 1);
        let corner = gdk::Gravity::NorthWest;
        menu.popup_at_rect(&window, &at, corner, corner, None);
    }
}
