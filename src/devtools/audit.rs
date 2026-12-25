//! Checks a page for faults that the people who build it want to know about, at the width
//! of a phone, of a tablet and of the window. The page is not loaded again for it.

use crate::browser::Browser;
use crate::devtools::resizing::{Resized, arrive_at};
use crate::format::PageSize;
use crate::page::Page;
use crate::page::frames::Token;
use crate::settings::policy;
use crate::sight::refs::Refs;
use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::json;
use std::fmt::Write as _;
use std::rc::Rc;

/// The width most phones have, and that of the usual tablet, in the pixels pages count in.
const NARROW: [i32; 2] = [360, 820];
/// Closer than this, two widths show the same.
const APART: i32 = 100;
/// Faults of one kind that are listed for the AI.
const LISTED: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Script,
    Request,
    Overflow,
    Image,
    Name,
    Contrast,
    Target,
    Page,
}

impl Kind {
    /// What breaks a page first.
    pub const ALL: [Self; 8] = [
        Self::Script,
        Self::Request,
        Self::Overflow,
        Self::Image,
        Self::Name,
        Self::Contrast,
        Self::Target,
        Self::Page,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Script => "Script errors",
            Self::Request => "Failed requests",
            Self::Overflow => "Wider than the page",
            Self::Image => "Broken pictures",
            Self::Name => "Missing names",
            Self::Contrast => "Low contrast",
            Self::Target => "Small targets",
            Self::Page => "Page",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Finding {
    pub kind: Kind,
    /// Number of the element in its document.
    pub id: Option<u32>,
    pub what: String,
    /// Where it is, in the words of a style sheet.
    pub place: String,
    pub detail: String,
    /// How often the same occurs.
    pub count: usize,
}

#[derive(Deserialize)]
struct Report {
    findings: Vec<Finding>,
    unknown: usize,
}

#[derive(Debug, Deserialize)]
pub struct ScriptError {
    pub text: String,
    pub source: String,
    pub line: u32,
}

/// A fault, the document it is in and the widths it occurs at.
#[derive(Debug)]
pub struct Fault {
    pub finding: Finding,
    pub frame: Token,
    pub widths: Vec<i32>,
}

#[derive(Debug, Default)]
pub struct Audit {
    pub widths: Vec<i32>,
    pub faults: Vec<Rc<Fault>>,
    /// Texts over pictures, whose contrast cannot be measured.
    pub unknown: usize,
    /// Embedded documents of other sites, which are not the makers' to change.
    pub foreign: usize,
}

/// Checks the page at every width that has room. Errors and requests count from `since`.
pub async fn check(browser: &Browser, page: &Rc<Page>, since: u64) -> Result<Audit> {
    if page.address().is_empty() {
        bail!("open a page first");
    }
    if page.is_frozen() {
        bail!("the page is waiting for an answer; answer it first");
    }
    page.settle().await;
    let mut audit = Audit::default();
    for error in errors(page, since).await {
        audit.add_event(Kind::Script, error.text, place(&error.source, error.line));
    }
    for (address, problem) in page.network.failures(since) {
        audit.add_event(Kind::Request, problem, address);
    }
    let full = browser.widest();
    let resized = Resized::new(browser);
    for width in widths(resized.before.map(|size| size.width), full) {
        let height = None;
        let size = PageSize { width, height };
        resized.show(Some(size));
        audit.measure(page, width).await?;
    }
    resized.show(None);
    audit.measure(page, full).await?;
    drop(resized);
    let order = |fault: &Rc<Fault>| {
        Kind::ALL
            .iter()
            .position(|kind| *kind == fault.finding.kind)
    };
    audit.faults.sort_by_key(order);
    Ok(audit)
}

/// The widths to check besides that of the window. The one the page has now is always among
/// them and replaces a common one that is close to it.
fn widths(now: Option<i32>, full: i32) -> Vec<i32> {
    let is_other = |width: i32, other: i32| (width - other).abs() >= APART;
    let mut widths: Vec<_> = NARROW.into_iter().filter(|w| w + APART < full).collect();
    if let Some(now) = now.filter(|now| *now != full) {
        widths.retain(|width| is_other(*width, now));
        widths.push(now);
        widths.sort_unstable();
    }
    widths
}

/// Script errors of the page since `since`, in milliseconds since 1970.
pub async fn errors(page: &Page, since: u64) -> Vec<ScriptError> {
    let mut all = Vec::new();
    for frame in page.frames.all() {
        let args = json!({ "since": since });
        let found = page.frames.call(&frame.token, "errors", args).await;
        // A frame that went away has nothing to tell.
        all.extend(found.unwrap_or_else(|_| Vec::<ScriptError>::new()));
    }
    all
}

/// Where a script went wrong, as editors and terminals write it.
pub fn place(source: &str, line: u32) -> String {
    match (source.is_empty(), line) {
        (true, _) => String::new(),
        (false, 0) => source.to_owned(),
        (false, line) => format!("{source}:{line}"),
    }
}

impl Audit {
    /// A fault that is not about an element.
    pub fn add_event(&mut self, kind: Kind, detail: String, place: String) {
        let known = self.changeable().find(|fault| {
            fault.finding.kind == kind
                && fault.finding.detail == detail
                && fault.finding.place == place
        });
        if let Some(fault) = known {
            fault.finding.count += 1;
            return;
        }
        self.faults.push(Rc::new(Fault {
            finding: Finding {
                kind,
                id: None,
                what: String::new(),
                place,
                detail,
                count: 1,
            },
            frame: "".into(),
            widths: Vec::new(),
        }));
    }

    /// The faults while the check collects them and nobody else holds them.
    fn changeable(&mut self) -> impl Iterator<Item = &mut Fault> {
        self.faults.iter_mut().filter_map(Rc::get_mut)
    }

    async fn measure(&mut self, page: &Page, width: i32) -> Result<()> {
        let main = arrive_at(page, width).await?;
        let site = policy::host(&main.url);
        let (own, foreign): (Vec<_>, Vec<_>) = page.frames.all().into_iter().partition(|frame| {
            // A document written into the page has no address of its own.
            let host = policy::host(&frame.url);
            host.is_none() || host == site
        });
        self.foreign = foreign.len();
        self.unknown = 0;
        self.widths.push(width);
        for frame in own {
            let args = json!({ "isTop": frame.path.is_empty() });
            let report: Result<Report> = page.frames.call(&frame.token, "audit", args).await;
            match report {
                Ok(report) => self.merge(&frame.token, width, report),
                Err(error) if frame.path.is_empty() => return Err(error),
                // A frame that went away has no faults.
                Err(_) => {}
            }
        }
        Ok(())
    }

    /// The same fault at several widths is one fault.
    fn merge(&mut self, frame: &Token, width: i32, report: Report) {
        self.unknown += report.unknown;
        for finding in report.findings {
            let known = self.changeable().find(|fault| {
                fault.finding.kind == finding.kind
                    && fault.frame == *frame
                    && fault.finding.id == finding.id
                    && (finding.id.is_some() || fault.finding.detail == finding.detail)
            });
            match known {
                Some(fault) => fault.widths.push(width),
                None => self.faults.push(Rc::new(Fault {
                    finding,
                    frame: frame.clone(),
                    widths: vec![width],
                })),
            }
        }
    }

    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Rc<Fault>> {
        self.faults
            .iter()
            .filter(move |fault| fault.finding.kind == kind)
    }

    /// The widths a fault occurs at, unless it is there at all of them.
    pub fn only_at(&self, fault: &Fault) -> Option<String> {
        let is_everywhere = fault.widths.is_empty() || fault.widths.len() == self.widths.len();
        (!is_everywhere).then(|| format!("at {}", listed(&fault.widths)))
    }

    /// The result in lines for the AI. Elements carry numbers it can use.
    pub fn describe(&self, refs: &Refs) -> Vec<String> {
        let mut lines = vec![format!("Checked at {}.", listed(&self.widths))];
        for kind in Kind::ALL {
            let faults: Vec<_> = self.of(kind).collect();
            if faults.is_empty() {
                continue;
            }
            lines.push(format!("{} ({}):", kind.title(), faults.len()));
            let shown = faults.iter().take(LISTED);
            lines.extend(shown.map(|fault| self.line(fault, refs)));
            if faults.len() > LISTED {
                lines.push(format!("  and {} more", faults.len() - LISTED));
            }
        }
        let clean: Vec<_> = Kind::ALL
            .into_iter()
            .filter(|kind| self.of(*kind).next().is_none())
            .map(|kind| kind.title().to_lowercase())
            .collect();
        if !clean.is_empty() {
            lines.push(format!("None: {}.", clean.join(", ")));
        }
        lines.extend(self.limits());
        lines
    }

    /// What the check could not see.
    pub fn limits(&self) -> Option<String> {
        let mut text = String::new();
        if self.unknown > 0 {
            let _ = write!(
                text,
                "The contrast of {} texts over pictures was not measured. ",
                self.unknown
            );
        }
        if self.foreign > 0 {
            let _ = write!(
                text,
                "{} embedded pages of other sites were not checked.",
                self.foreign
            );
        }
        (!text.is_empty()).then(|| text.trim_end().to_owned())
    }

    fn line(&self, fault: &Fault, refs: &Refs) -> String {
        let finding = &fault.finding;
        let mut line = String::from("  ");
        if let Some(id) = finding.id {
            let _ = write!(line, "[{}] ", refs.number(&fault.frame, id));
        }
        if !finding.what.is_empty() {
            let _ = write!(line, "{}: ", finding.what);
        }
        line.push_str(&finding.detail);
        if finding.count > 1 {
            let _ = write!(line, "; {} times", finding.count);
        }
        if let Some(widths) = self.only_at(fault) {
            let _ = write!(line, "; {widths}");
        }
        if !finding.place.is_empty() {
            let _ = write!(line, "; {}", finding.place);
        }
        line
    }
}

/// Waits until the page itself has the new width, and for what it does then.
fn listed(widths: &[i32]) -> String {
    let names: Vec<_> = widths.iter().map(i32::to_string).collect();
    match names.split_last() {
        Some((last, [])) => format!("{last} px"),
        Some((last, rest)) => format!("{} and {last} px", rest.join(", ")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::widths;

    #[test]
    fn the_width_in_use_is_always_checked() {
        assert_eq!(widths(None, 1200), [360, 820]);
        assert_eq!(widths(None, 826), [360]);
        assert_eq!(widths(Some(750), 826), [360, 750]);
        assert_eq!(widths(Some(390), 1200), [390, 820]);
        assert_eq!(widths(Some(1200), 1200), [360, 820]);
    }
}
