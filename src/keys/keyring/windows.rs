//! The Credential Manager of Windows, which encrypts entries for the person's account. It
//! finds them by one name only, so everything else is written inside the entry.

use super::About;
use anyhow::{Context as _, Result, bail};
use gtk::glib;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredEnumerateW, CredFree, CredWriteW,
};
use windows::core::{HSTRING, PWSTR, w};

const OURS: &str = "Browai/";

#[derive(Serialize, Deserialize)]
struct Entry {
    about: BTreeMap<String, String>,
    secret: String,
}

impl Entry {
    fn fits(&self, about: &About<'_>) -> bool {
        let is_so = |(name, value): (&&str, &&str)| {
            self.about.get(*name).map(String::as_str) == Some(*value)
        };
        about.iter().all(is_so)
    }

    /// The same for the same things, so that storing again replaces.
    fn name(&self) -> String {
        let mut hasher = Sha256::new();
        for (name, value) in &self.about {
            // Lengths keep "ab" and "c" apart from "a" and "bc".
            hasher.update((name.len() as u64).to_le_bytes());
            hasher.update(name);
            hasher.update((value.len() as u64).to_le_bytes());
            hasher.update(value);
        }
        let start = &hasher.finalize()[..16];
        start.iter().fold(OURS.to_owned(), |mut name, byte| {
            let _ = write!(name, "{byte:02x}");
            name
        })
    }
}

pub async fn search(about: About<'_>) -> Result<Vec<HashMap<String, String>>> {
    let found = every()?.into_iter().filter(|entry| entry.fits(&about));
    Ok(found
        .map(|entry| entry.about.into_iter().collect())
        .collect())
}

pub async fn lookup(about: About<'_>) -> Result<Option<glib::GString>> {
    let found = every()?.into_iter().find(|entry| entry.fits(&about));
    Ok(found.map(|entry| entry.secret.into()))
}

pub async fn store(about: About<'_>, label: &str, secret: &str) -> Result<()> {
    let about = about
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    let entry = Entry {
        about: about.collect(),
        secret: secret.to_owned(),
    };
    let mut content = serde_json::to_vec(&entry)?;
    if content.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        bail!("this is too long for the password store of Windows");
    }
    let (name, user) = (HSTRING::from(entry.name()), HSTRING::from(label));
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_ptr().cast_mut()),
        UserName: PWSTR(user.as_ptr().cast_mut()),
        CredentialBlobSize: content.len() as u32,
        CredentialBlob: content.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: every pointer is to something that lives until after the call, which copies
    // what it is given and writes to none of it.
    let stored = unsafe { CredWriteW(&credential, 0) };
    stored.context("the password store of Windows did not take it")
}

pub async fn clear(about: About<'_>) -> Result<()> {
    for entry in every()?.iter().filter(|entry| entry.fits(&about)) {
        let name = HSTRING::from(entry.name());
        // SAFETY: the name lives until the call returns.
        let gone = unsafe { CredDeleteW(&name, CRED_TYPE_GENERIC, None) };
        gone.context("the password store of Windows did not forget it")?;
    }
    Ok(())
}

/// Everything Browai has there, of every profile.
fn every() -> Result<Vec<Entry>> {
    let (mut count, mut list) = (0, std::ptr::null_mut());
    // SAFETY: both places are ours to write to.
    let listed = unsafe { CredEnumerateW(w!("Browai/*"), None, &mut count, &mut list) };
    match listed {
        Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(Vec::new()),
        other => other.context("the password store of Windows did not open")?,
    }
    // SAFETY: the call succeeded, so `list` has `count` pointers to entries that are valid
    // until `CredFree`, and each says how long its content is. Nothing is kept of them.
    let entries = unsafe {
        let all = std::slice::from_raw_parts(list, count as usize);
        let entries = all.iter().filter_map(|one| {
            let one = &**one;
            if one.CredentialBlob.is_null() {
                return None;
            }
            let content =
                std::slice::from_raw_parts(one.CredentialBlob, one.CredentialBlobSize as usize);
            serde_json::from_slice(content).ok()
        });
        let entries = entries.collect();
        CredFree(list.cast());
        entries
    };
    Ok(entries)
}
