//! Everything a page or the engine can ask the user, in one place.

use crate::raw;
use anyhow::{Result, bail};
use gtk::gio::TlsCertificate;
use std::path::PathBuf;
use webkit2gtk::{
    AuthenticationRequest, AuthenticationRequestExt, Credential, CredentialPersistence,
    FileChooserRequest, FileChooserRequestExt, OptionMenu, OptionMenuExt, PermissionRequest,
    PermissionRequestExt, ScriptDialog, ScriptDialogType,
};

pub enum Prompt {
    Dialog(ScriptDialog),
    Files(FileChooserRequest),
    Permission {
        wants: String,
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
    /// Script dialogs stop the page, so nothing can be read until they are answered.
    pub fn freezes_page(&self) -> bool {
        matches!(self, Self::Dialog(_))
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
                format!("the certificate of {host} is not trusted ({problem})")
            }
            Self::Options(menu) => {
                let labels: Vec<_> = option_labels(menu)
                    .into_iter()
                    .map(|(_, label)| label)
                    .collect();
                format!("open list of options: {}", labels.join(" / "))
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
            Self::Permission { .. } => "answer accept=true or false",
            Self::SignIn(_) => "answer with user and password, or accept=false",
            Self::Certificate { .. } => {
                "answer accept=true only if the person agreed to open it anyway"
            }
            Self::Options(_) => "answer with option=label, or accept=false",
        }
    }

    /// Whether a plain yes settles it, without a file, a password or a choice.
    pub fn takes_plain_yes(&self) -> bool {
        matches!(
            self,
            Self::Dialog(_) | Self::Permission { .. } | Self::Certificate { .. }
        )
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
            Self::Certificate { .. } => Ok(()),
            Self::Options(menu) => pick_option(menu, answer),
        }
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
            let credential = Credential::new(user, password, CredentialPersistence::ForSession);
            raw::authenticate(request, &credential);
        }
        _ if answer.accept => bail!("give both user and password, or accept=false to cancel"),
        _ => request.cancel(),
    }
    Ok(())
}

fn option_labels(menu: &OptionMenu) -> Vec<(u32, String)> {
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
