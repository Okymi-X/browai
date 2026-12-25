//! Everything a page or the engine can ask the user, in one place.

use crate::browser::signing::{Entered, PasskeyAsk};
use crate::engine::web::{
    self, AuthenticationRequest, AuthenticationRequestExt, FileChooserRequest,
    FileChooserRequestExt, OptionMenu, OptionMenuExt, PermissionRequest, PermissionRequestExt,
    ScriptDialog, ScriptDialogType, TlsCertificate,
};
use crate::settings::options::Permission;
use anyhow::{Result, bail};
use gtk::gio::TlsCertificateFlags;
use std::path::PathBuf;
use std::rc::Rc;

pub enum Prompt {
    Dialog(ScriptDialog),
    Files(FileChooserRequest),
    Permission {
        /// What the settings call it.
        kinds: Vec<Permission>,
        /// The words after "wants".
        wants: String,
        /// It would let the site see or hear the person.
        is_for_the_person: bool,
        request: PermissionRequest,
    },
    SignIn(AuthenticationRequest),
    Certificate {
        address: String,
        host: String,
        certificate: TlsCertificate,
        problem: String,
    },
    Options(OptionMenu),
    /// Whether to keep what the person signed in with. Only asked while they drive.
    Keep(Entered),
    Passkey(Rc<PasskeyAsk>),
    /// The page does not answer. Yes loads it again, no waits for it.
    Stuck,
}

/// How to resolve a prompt.
#[derive(Debug, Default)]
pub struct Answer {
    pub accept: bool,
    pub text: Option<String>,
    pub user: Option<String>,
    pub password: Option<String>,
    pub files: Vec<PathBuf>,
    pub option: Option<String>,
}

impl Prompt {
    pub fn permission(request: &PermissionRequest) -> Self {
        let wish = web::wish(request);
        Self::Permission {
            kinds: wish.kinds(),
            wants: wish.words(),
            is_for_the_person: wish.is_for_the_person(),
            request: request.clone(),
        }
    }

    pub fn certificate(
        address: &str,
        certificate: &TlsCertificate,
        flaws: TlsCertificateFlags,
    ) -> Self {
        let host = address.split('/').nth(2).unwrap_or_default();
        Self::Certificate {
            address: address.to_owned(),
            host: host.split(':').next().unwrap_or_default().to_owned(),
            certificate: certificate.clone(),
            problem: problem(flaws),
        }
    }

    /// Whether it is about giving up what was entered on the page.
    pub fn is_about_leaving(&self) -> bool {
        matches!(self, Self::Dialog(dialog)
            if dialog.dialog_type() == ScriptDialogType::BeforeUnloadConfirm)
    }

    /// Nothing can be read from the page until it is answered.
    pub fn freezes_page(&self) -> bool {
        matches!(self, Self::Dialog(_) | Self::Stuck)
    }

    /// Whether it would let the site see or hear the person, or vouch for them. That is not
    /// the AI's to give: a page could talk it into it.
    pub fn is_for_the_person(&self) -> bool {
        match self {
            Self::Permission {
                is_for_the_person, ..
            } => *is_for_the_person,
            Self::Keep(_) | Self::Passkey(_) => true,
            _ => false,
        }
    }

    /// What is being asked, and how the model answers it.
    pub fn describe(&self) -> String {
        format!("{}. {}", self.question(), self.how_to_answer())
    }

    /// What is being asked, in words that suit the person as well.
    pub fn question(&self) -> String {
        match self {
            Self::Dialog(dialog) => dialog_question(dialog),
            Self::Files(request) => format!(
                "file chooser ({}{})",
                if request.selects_multiple() {
                    "several files"
                } else {
                    "one file"
                },
                accepted_types(request)
            ),
            Self::Permission { wants, .. } => format!("the site wants {wants}"),
            Self::SignIn(request) => format!(
                "{} asks for a user name and password (realm \"{}\")",
                request.host().unwrap_or_default(),
                request.realm().unwrap_or_default()
            ),
            Self::Certificate { host, problem, .. } => {
                format!("the certificate of {host} is not trusted: {problem}")
            }
            Self::Options(menu) => {
                let labels: Vec<_> = option_labels(menu)
                    .into_iter()
                    .map(|(_, label)| label)
                    .collect();
                format!("open list of options: {}", labels.join(" / "))
            }
            Self::Keep(_) => "whether to keep a sign-in".into(),
            Self::Passkey(ask) if ask.new_name().is_some() => {
                "the site wants to make a passkey".into()
            }
            Self::Passkey(_) => "the site asks for a passkey".into(),
            Self::Stuck => {
                "the page does not answer, as one of its scripts does not come to an end".into()
            }
        }
    }

    fn how_to_answer(&self) -> &'static str {
        match self {
            Self::Dialog(dialog) => match dialog.dialog_type() {
                ScriptDialogType::Alert => "Close it with answer accept=true",
                ScriptDialogType::Prompt => "answer with text, or accept=false",
                _ => "answer accept=true or false",
            },
            Self::Files(_) => "answer with files=[paths], or accept=false",
            _ if self.is_for_the_person() => {
                "Only the person can allow it: hand off with this question, or answer accept=false"
            }
            Self::Permission { .. } => "answer accept=true or false",
            Self::SignIn(_) => "answer with user and password, or accept=false",
            Self::Stuck => {
                "answer accept=true to load it again (what was entered there is lost) or accept=false to wait for it, or navigate somewhere else"
            }
            Self::Certificate { .. } => {
                "answer accept=true only if the person agreed to open it anyway"
            }
            _ => "answer with option=label, or accept=false",
        }
    }

    pub fn resolve(&self, answer: &Answer) -> Result<()> {
        match self {
            Self::Dialog(dialog) => {
                answer_dialog(dialog, answer);
                Ok(())
            }
            Self::Files(request) => choose_files(request, answer),
            Self::Permission { request, .. } => {
                if answer.accept {
                    request.allow();
                } else {
                    request.deny();
                }
                Ok(())
            }
            Self::SignIn(request) => sign_in(request, answer),
            // The browser does what follows.
            Self::Certificate { .. } | Self::Keep(_) | Self::Passkey(_) | Self::Stuck => Ok(()),
            Self::Options(menu) => pick_option(menu, answer),
        }
    }
}

/// What is wrong with a certificate, in words that suit the person as well.
fn problem(flaws: TlsCertificateFlags) -> String {
    let known = [
        (
            TlsCertificateFlags::UNKNOWN_CA,
            "nobody this computer trusts has confirmed it",
        ),
        (
            TlsCertificateFlags::BAD_IDENTITY,
            "it belongs to another site",
        ),
        (TlsCertificateFlags::NOT_ACTIVATED, "it is not valid yet"),
        (TlsCertificateFlags::EXPIRED, "it has expired"),
        (TlsCertificateFlags::REVOKED, "it was withdrawn"),
        (TlsCertificateFlags::INSECURE, "its encryption is too weak"),
    ];
    let found = known.into_iter().filter(|(flaw, _)| flaws.contains(*flaw));
    let found: Vec<_> = found.map(|(_, words)| words).collect();
    if found.is_empty() {
        "it is damaged".into()
    } else {
        found.join(", and ")
    }
}

fn accepted_types(request: &FileChooserRequest) -> String {
    let types = request.mime_types();
    if types.is_empty() {
        String::new()
    } else {
        format!(", accepts {}", types.join(", "))
    }
}

fn answer_dialog(dialog: &ScriptDialog, answer: &Answer) {
    let accept = answer.accept || answer.text.is_some();
    match dialog.dialog_type() {
        ScriptDialogType::Confirm | ScriptDialogType::BeforeUnloadConfirm => {
            dialog.confirm_set_confirmed(accept);
        }
        ScriptDialogType::Prompt if accept => {
            let default = dialog.prompt_get_default_text().unwrap_or_default();
            dialog.prompt_set_text(answer.text.as_deref().unwrap_or(&default));
        }
        _ => {}
    }
    dialog.close();
}

fn choose_files(request: &FileChooserRequest, answer: &Answer) -> Result<()> {
    if answer.files.is_empty() {
        if answer.accept {
            bail!("give the files to upload, or accept=false to cancel");
        }
        request.cancel();
        return Ok(());
    }
    if answer.files.len() > 1 && !request.selects_multiple() {
        bail!("this chooser takes one file only");
    }
    let paths: Vec<_> = answer
        .files
        .iter()
        .map(|path| path.to_string_lossy())
        .collect();
    request.select_files(&paths.iter().map(AsRef::as_ref).collect::<Vec<&str>>());
    Ok(())
}

fn sign_in(request: &AuthenticationRequest, answer: &Answer) -> Result<()> {
    match (&answer.user, &answer.password) {
        (Some(user), Some(password)) => {
            web::sign_in(request, user, password);
        }
        _ if answer.accept => bail!("give both user and password, or accept=false to cancel"),
        _ => request.cancel(),
    }
    Ok(())
}

/// What can be picked from a list, with its place there.
pub(crate) fn option_labels(menu: &OptionMenu) -> Vec<(u32, String)> {
    (0..menu.n_items())
        .filter_map(|index| {
            let mut item = menu.item(index)?;
            let usable = item.is_enabled() && !item.is_group_label();
            usable.then(|| (index, item.label().unwrap_or_default().trim().to_owned()))
        })
        .collect()
}

fn pick_option(menu: &OptionMenu, answer: &Answer) -> Result<()> {
    if let Some(wanted) = &answer.option {
        let options = option_labels(menu);
        let Some((index, _)) = options.iter().find(|(_, label)| label == wanted.trim()) else {
            bail!("no option \"{wanted}\"");
        };
        menu.activate_item(*index);
    } else if answer.accept {
        bail!("name the option to pick, or accept=false to close the list");
    }
    menu.close();
    Ok(())
}

fn dialog_question(dialog: &ScriptDialog) -> String {
    let message = dialog.message().unwrap_or_default();
    match dialog.dialog_type() {
        ScriptDialogType::Alert => format!("alert dialog: \"{message}\""),
        ScriptDialogType::Confirm => format!("confirm dialog: \"{message}\""),
        ScriptDialogType::Prompt => format!(
            "input dialog: \"{message}\" (default \"{}\")",
            dialog.prompt_get_default_text().unwrap_or_default()
        ),
        _ => "the page asks to confirm leaving it".into(),
    }
}
