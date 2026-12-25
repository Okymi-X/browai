//! What Browai keeps in the keyring of the system. Another profile has its own, and a
//! private window has none.

use super::Pin;
use super::passkey::Passkey;
use anyhow::{Context, Result, anyhow};
use gtk::glib;
use libsecret::prelude::*;
use libsecret::{COLLECTION_DEFAULT, Schema, SchemaAttributeType, SchemaFlags, SearchFlags};
use std::collections::HashMap;
use std::path::Path;

const SCHEMA: &str = "app.browai.Browser";
/// What an entry can be found by. The keyring does not treat these as secret.
const PROFILE: &str = "profile";
const KIND: &str = "kind";
/// The origin of a sign-in, or the site a passkey is for.
const PLACE: &str = "place";
/// The name to sign in with, or the public id of a passkey.
const ACCOUNT: &str = "account";
/// Whom a passkey belongs to, as the site knows them, and as the person does.
const USER: &str = "user";
const NAME: &str = "name";

const SIGN_IN: &str = "sign-in";
const PASSKEY: &str = "passkey";
const PIN: &str = "pin";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    SignIn { origin: String, name: String },
    Passkey(Passkey),
}

pub struct Vault {
    /// Nothing for a private window.
    profile: Option<String>,
}

impl Vault {
    pub fn open(profile: Option<&Path>) -> Self {
        Self {
            profile: profile.map(|folder| folder.to_string_lossy().into_owned()),
        }
    }

    pub fn is_there(&self) -> bool {
        self.profile.is_some()
    }

    /// Everything, by site and name. Does not ask to unlock the keyring.
    pub async fn all(&self) -> Result<Vec<Kept>> {
        let mut all = self.search(&[]).await?;
        all.sort_by_key(Kept::order);
        Ok(all)
    }

    /// The names that are kept for a site.
    pub async fn names(&self, origin: &str) -> Result<Vec<String>> {
        let kept = self.search(&[(KIND, SIGN_IN), (PLACE, origin)]).await?;
        let mut names: Vec<_> = kept
            .into_iter()
            .filter_map(|one| match one {
                Kept::SignIn { name, .. } => Some(name),
                Kept::Passkey(_) => None,
            })
            .collect();
        names.sort();
        Ok(names)
    }

    pub async fn password(&self, origin: &str, name: &str) -> Result<Option<glib::GString>> {
        self.lookup(&[(KIND, SIGN_IN), (PLACE, origin), (ACCOUNT, name)])
            .await
    }

    pub async fn keep_password(&self, origin: &str, name: &str, password: &str) -> Result<()> {
        let label = format!("{name} at {origin} (Browai)");
        let about = [(KIND, SIGN_IN), (PLACE, origin), (ACCOUNT, name)];
        self.store(&about, &label, password).await
    }

    /// The passkeys for a site.
    pub async fn passkeys(&self, site: &str) -> Result<Vec<Passkey>> {
        let kept = self.search(&[(KIND, PASSKEY), (PLACE, site)]).await?;
        Ok(kept
            .into_iter()
            .filter_map(|one| match one {
                Kept::Passkey(key) => Some(key),
                Kept::SignIn { .. } => None,
            })
            .collect())
    }

    pub async fn secret_of(&self, key: &Passkey) -> Result<glib::GString> {
        self.lookup(&[(KIND, PASSKEY), (PLACE, &key.site), (ACCOUNT, &key.id)])
            .await?
            .context("the passkey is no longer in the keyring")
    }

    pub async fn keep_passkey(&self, key: &Passkey, secret: &str) -> Result<()> {
        let label = format!("Passkey of {} at {} (Browai)", key.name, key.site);
        let about = [
            (KIND, PASSKEY),
            (PLACE, key.site.as_str()),
            (ACCOUNT, &key.id),
            (USER, &key.user),
            (NAME, &key.name),
        ];
        self.store(&about, &label, secret).await
    }

    pub async fn pin(&self) -> Result<Option<Pin>> {
        let kept = self.lookup(&[(KIND, PIN)]).await?;
        Ok(kept.map(|kept| Pin::read(&kept)))
    }

    pub async fn keep_pin(&self, pin: &Pin) -> Result<()> {
        self.store(&[(KIND, PIN)], "PIN for passkeys (Browai)", pin.keep())
            .await
    }

    /// Forgets one entry. The PIN goes with the last passkey, as it guards nothing then.
    pub async fn forget(&self, kept: &Kept) -> Result<()> {
        match kept {
            Kept::SignIn { origin, name } => {
                self.clear(&[(KIND, SIGN_IN), (PLACE, origin), (ACCOUNT, name)])
                    .await
            }
            Kept::Passkey(key) => {
                self.clear(&[(KIND, PASSKEY), (PLACE, &key.site), (ACCOUNT, &key.id)])
                    .await?;
                if self.search(&[(KIND, PASSKEY)]).await?.is_empty() {
                    self.clear(&[(KIND, PIN)]).await?;
                }
                Ok(())
            }
        }
    }

    fn about<'a>(&'a self, more: &[(&'a str, &'a str)]) -> Result<HashMap<&'a str, &'a str>> {
        let profile = self.profile.as_deref();
        let profile = profile.context("a private window keeps no sign-ins")?;
        let mut about = HashMap::from([(PROFILE, profile)]);
        about.extend(more.iter().copied());
        Ok(about)
    }

    async fn search(&self, about: &[(&str, &str)]) -> Result<Vec<Kept>> {
        let (schema, about) = (schema(), self.about(about)?);
        let found = libsecret::password_search_future(Some(&schema), about, SearchFlags::ALL);
        let found = found.await.map_err(explain)?;
        Ok(found
            .iter()
            .filter_map(|one| Kept::read(one.attributes()))
            .collect())
    }

    async fn lookup(&self, about: &[(&str, &str)]) -> Result<Option<glib::GString>> {
        let (schema, about) = (schema(), self.about(about)?);
        let found = libsecret::password_lookup_future(Some(&schema), about);
        found.await.map_err(explain)
    }

    async fn store(&self, about: &[(&str, &str)], label: &str, secret: &str) -> Result<()> {
        let about = self.about(about)?;
        let place = Some(COLLECTION_DEFAULT.as_str());
        libsecret::password_store_future(Some(&schema()), about, place, label, secret)
            .await
            .map_err(explain)
    }

    async fn clear(&self, about: &[(&str, &str)]) -> Result<()> {
        let about = self.about(about)?;
        libsecret::password_clear_future(Some(&schema()), about)
            .await
            .map_err(explain)
    }
}

impl Kept {
    fn read(mut about: HashMap<String, String>) -> Option<Self> {
        let mut take = |name: &str| about.remove(name);
        let kind = take(KIND)?;
        match kind.as_str() {
            SIGN_IN => Some(Self::SignIn {
                origin: take(PLACE)?,
                name: take(ACCOUNT)?,
            }),
            PASSKEY => Some(Self::Passkey(Passkey {
                site: take(PLACE)?,
                id: take(ACCOUNT)?,
                user: take(USER)?,
                name: take(NAME)?,
            })),
            _ => None,
        }
    }

    /// The site as the person knows it, and the name there.
    pub fn title(&self) -> (&str, &str) {
        match self {
            Self::SignIn { origin, name } => (origin.trim_start_matches("https://"), name),
            Self::Passkey(key) => (&key.site, &key.name),
        }
    }

    fn order(&self) -> (String, String) {
        let (site, name) = self.title();
        (site.trim_start_matches("www.").to_owned(), name.to_owned())
    }
}

fn schema() -> Schema {
    let names = [PROFILE, KIND, PLACE, ACCOUNT, USER, NAME];
    let attributes = names.map(|name| (name, SchemaAttributeType::String));
    Schema::new(SCHEMA, SchemaFlags::NONE, HashMap::from(attributes))
}

/// Most failures mean that there is no keyring, or that the person did not unlock it.
fn explain(error: glib::Error) -> anyhow::Error {
    if error.matches(gtk::gio::DBusError::ServiceUnknown) {
        anyhow!(
            "this computer has no keyring to keep sign-ins in. Install one, such as gnome-keyring"
        )
    } else {
        anyhow!("the keyring did not open: {}", error.message())
    }
}
