//! Where the keyboard is: it goes from part to part of the window, and its outline shows
//! only while someone uses it.

use crate::browser::Browser;
use crate::shell::Shell;
use crate::shell::cards::question::Question;

use crate::engine::web::WebView;
use gtk::prelude::*;

const ANY_BUTTON: u32 = 0;

/// GTK shows outlines from the first key on; this takes them away with the next click. Works
/// as long as the gesture is kept.
pub fn outline_for_keys(window: &gtk::Window) -> gtk::Gesture {
    // A field shows that it waits for words, however one came to it.
    window.connect_local("set-focus", true, |values| {
        let window = values[0].get::<gtk::Window>().ok()?;
        if window.focused_widget()?.is::<gtk::Entry>() {
            window.set_focus_visible(true);
        }
        None
    });
    // GTK only remembers the change and draws it some time later.
    window.connect_focus_visible_notify(|window| {
        if let Some(widget) = window.focused_widget() {
            widget.queue_draw();
        }
    });
    let press = gtk::GestureMultiPress::new(window);
    press.set_button(ANY_BUTTON);
    press.set_propagation_phase(gtk::PropagationPhase::Capture);
    let target = window.downgrade();
    press.connect_pressed(move |_, _, _, _| {
        if let Some(window) = target.upgrade() {
            window.set_focus_visible(false);
        }
    });
    press.upcast()
}

impl Shell {
    /// The open question of this page, if it is on screen.
    fn question_over(&self, view: &WebView) -> Option<&Question> {
        let mut frames = self.frames.iter();
        let frame = frames.find(|frame| view.is_ancestor(&frame.page))?;
        Some(&*frame.question).filter(|question| question.is_open())
    }

    /// Gives the keyboard to the page in front, or to what that page asks the person.
    pub(crate) fn focus_page(&self, browser: &Browser) {
        let Some(page) = browser.current() else {
            return;
        };
        let question = self.question_over(&page.view);
        match question.filter(|_| browser.person_in_control()) {
            Some(question) => question.focus(),
            None => page.view.grab_focus(),
        }
    }

    /// Takes the keyboard to the next part of the window, or to the one before.
    pub(crate) fn step_part(&self, browser: &Browser, is_back: bool) {
        let Some(page) = browser.current() else {
            return;
        };
        let sidebar: &gtk::Widget = self.sidebar.widget.upcast_ref();
        let question = self.question_over(&page.view);
        let mut parts: Vec<&gtk::Widget> = Vec::new();
        if !page.is_frozen() {
            parts.push(page.view.upcast_ref());
        }
        parts.extend(question.map(|question| question.widget.upcast_ref::<gtk::Widget>()));
        parts.push(sidebar);
        let bars: [&gtk::Widget; 3] = [
            self.rail.widget.upcast_ref(),
            self.inspectors.widget.upcast_ref(),
            self.developer.widget.upcast_ref(),
        ];
        parts.extend(bars.into_iter().filter(|bar| bar.is_visible()));
        let focused = self.window.focused_widget();
        let has_it = |part: &&gtk::Widget| {
            focused
                .as_ref()
                .is_some_and(|widget| widget == *part || widget.is_ancestor(*part))
        };
        let here = parts.iter().position(has_it).unwrap_or_default();
        let step = if is_back { parts.len() - 1 } else { 1 };
        let next = parts[(here + step) % parts.len()];
        if next == sidebar {
            self.drawer.focus();
            return;
        }
        self.drawer.slide_back();
        if next.is::<WebView>() {
            next.grab_focus();
        } else if let Some(question) = question.filter(|question| question.widget == *next) {
            question.focus();
        } else {
            next.child_focus(gtk::DirectionType::TabForward);
        }
    }
}
