//! What Windows says about light and dark in programs, which GTK does not ask for.

use gtk::glib;
use std::cell::OnceCell;
use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::core::Result;

thread_local! {
    /// Changes are only heard as long as it is there.
    static COLORS: OnceCell<UISettings> = const { OnceCell::new() };
}

pub fn watch() {
    match listen() {
        Ok(colors) => {
            super::wish(meaning(&colors).ok());
            COLORS.with(|kept| kept.set(colors)).ok();
        }
        Err(error) => eprintln!("browai: Windows does not say whether it is dark: {error}"),
    }
}

fn listen() -> Result<UISettings> {
    let colors = UISettings::new()?;
    colors.ColorValuesChanged(&TypedEventHandler::new(|_, _| {
        // This is not the thread of the window.
        glib::MainContext::default().invoke(|| {
            let dark = COLORS.with(|kept| kept.get().and_then(|colors| meaning(colors).ok()));
            super::wish(dark);
        });
        Ok(())
    }))?;
    Ok(colors)
}

/// The ground of programs is either black or white there.
fn meaning(colors: &UISettings) -> Result<bool> {
    let ground = colors.GetColorValue(UIColorType::Background)?;
    Ok(ground.R < 128)
}
