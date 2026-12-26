//! Links of other programs. The window that is already open takes them, and the person can
//! make Browai what the desktop opens links with.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{become_default, is_default, pass_on, receive};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{become_default, is_default, pass_on, receive};

use super::Browser;
use crate::settings::policy;
use anyhow::{Result, bail};

const SCHEMES: [&str; 2] = ["https", "http"];

impl Browser {
    /// Opens what another program gave, and comes to the front. The desktop may have sent a
    /// `token` that allows it to.
    fn take_links(&self, typed: &[String], token: Option<&str>) -> Result<()> {
        if self.has_ai() {
            // What the person opens is not the AI's to see.
            bail!("an AI drives this window");
        }
        for typed in typed {
            let address = policy::destination(typed)?;
            let empty = self
                .current()
                .filter(|page| page.address().is_empty() && !page.is_loading());
            empty.unwrap_or_else(|| self.new_tab()).visit(&address);
        }
        self.shell.come_forward(token);
        Ok(())
    }
}
