//! The keyring of the desktop, as every other program there uses it.

use super::About;
use crate::keys::vault::NAMES;
use anyhow::{Result, anyhow};
use gtk::glib;
use libsecret::prelude::*;
use libsecret::{COLLECTION_DEFAULT, Schema, SchemaAttributeType, SchemaFlags, SearchFlags};
use std::collections::HashMap;

const SCHEMA: &str = "app.browai.Browser";

/// Does not ask to unlock the keyring.
pub async fn search(about: About<'_>) -> Result<Vec<HashMap<String, String>>> {
    let schema = schema();
    let found = libsecret::password_search_future(Some(&schema), about, SearchFlags::ALL);
    let found = found.await.map_err(explain)?;
    Ok(found.iter().map(|one| one.attributes()).collect())
}

pub async fn lookup(about: About<'_>) -> Result<Option<glib::GString>> {
    let schema = schema();
    let found = libsecret::password_lookup_future(Some(&schema), about);
    found.await.map_err(explain)
}

pub async fn store(about: About<'_>, label: &str, secret: &str) -> Result<()> {
    let place = Some(COLLECTION_DEFAULT.as_str());
    libsecret::password_store_future(Some(&schema()), about, place, label, secret)
        .await
        .map_err(explain)
}

pub async fn clear(about: About<'_>) -> Result<()> {
    libsecret::password_clear_future(Some(&schema()), about)
        .await
        .map_err(explain)
}

fn schema() -> Schema {
    let attributes = NAMES.map(|name| (name, SchemaAttributeType::String));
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
