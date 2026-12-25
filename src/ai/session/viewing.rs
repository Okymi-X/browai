//! Looking at a page: what is in sight, a part of it, all of it, or on several screens.

use super::{Done, Session};
use crate::ai::actions::{Look, Show};
use crate::ai::observe::{self, Reply};
use crate::control;
use crate::engine::web::WebViewExt;
use crate::page::Page;
use crate::sight::overview::{self, Long};
use anyhow::{Result, bail};
use std::fmt::Write as _;
use std::rc::Rc;

impl Session {
    pub(super) async fn look(&self, page: &Rc<Page>, look: Look) -> Result<Done> {
        let ways = [look.region.is_some(), look.whole, !look.on.is_empty()];
        if ways.into_iter().filter(|is_asked| *is_asked).count() > 1 {
            bail!("give one of region, whole or on");
        }
        let marks = look.marks.unwrap_or(true);
        if let Some(region) = look.region {
            let part = observe::region(&self.browser, page, region, marks).await?;
            return Ok(Done::Told(part));
        }
        let loaded = page.settle().await;
        if look.whole || !look.on.is_empty() {
            if page.is_frozen() || page.view.uri().is_none() {
                bail!("there is no page to show; open one or answer its question first");
            }
            let reply = if look.whole {
                whole(page).await?
            } else {
                self.on_screens(page, &look.on).await?
            };
            return Ok(Done::Told(reply));
        }
        let show = if marks { Show::Image } else { Show::Text };
        let mut reply = observe::page(&self.browser, page, show, loaded).await?;
        if !marks && !page.is_frozen() {
            reply.images = vec![observe::image(page, control::whole_view(page), &[]).await?];
        }
        Ok(Done::Told(reply))
    }

    async fn on_screens(&self, page: &Rc<Page>, names: &[String]) -> Result<Reply> {
        let picture = overview::side_by_side(&self.browser, page, names).await?;
        let text = format!(
            "\"{}\" on {} next to each other, resized without loading it again. For what a site only sends to a real device, use settings with device. Positions in this picture cannot be clicked.\n",
            page.title(),
            names.join(", "),
        );
        let images = vec![picture];
        Ok(Reply { text, images })
    }
}

async fn whole(page: &Rc<Page>) -> Result<Reply> {
    let long = Long::capture(page).await?;
    let (images, shown) = long.pieces()?;
    let (width, height) = long.size();
    let mut text = format!(
        "\"{}\" from top to bottom, {width:.0}x{height:.0}, in {} pictures. Positions in them cannot be clicked; use name or ref.\n",
        page.title(),
        images.len(),
    );
    if height - shown >= 1.0 {
        let _ = writeln!(
            text,
            "The last {:.0} px are not shown; scroll there, or read the page.",
            height - shown
        );
    }
    Ok(Reply { text, images })
}
