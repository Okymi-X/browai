//! The PIN by which the person shows that it is them, for sites that want to be sure.

use super::random;
use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;
use pbkdf2::pbkdf2_hmac_array;
use sha2::Sha256;

const ROUNDS: u32 = 600_000;
const SHORTEST: usize = 6;

/// What is kept of a PIN: enough to know it again, not enough to read it.
#[derive(Clone, PartialEq, Eq)]
pub struct Pin(String);

impl Pin {
    pub fn choose(typed: &str) -> Result<Self> {
        if typed.chars().count() < SHORTEST {
            bail!("Choose a PIN with at least {SHORTEST} characters.");
        }
        let salt = random::<16>()?;
        let known = scramble(typed, &salt);
        Ok(Self(format!(
            "{}.{}",
            BASE64.encode(salt),
            BASE64.encode(known)
        )))
    }

    /// As it was kept.
    pub fn read(kept: &str) -> Self {
        Self(kept.to_owned())
    }

    pub fn keep(&self) -> &str {
        &self.0
    }

    pub fn is(&self, typed: &str) -> Result<bool> {
        let broken = "the PIN in the keyring cannot be read";
        let (salt, known) = self.0.split_once('.').context(broken)?;
        let salt = BASE64.decode(salt).context(broken)?;
        let known = BASE64.decode(known).context(broken)?;
        // Compared without stopping at the first difference.
        let off = scramble(typed, &salt)
            .iter()
            .zip(&known)
            .fold(0, |off, (one, other)| off | (one ^ other));
        Ok(known.len() == 32 && off == 0)
    }
}

fn scramble(typed: &str, salt: &[u8]) -> [u8; 32] {
    pbkdf2_hmac_array::<Sha256, 32>(typed.as_bytes(), salt, ROUNDS)
}

#[cfg(test)]
mod tests {
    use super::Pin;

    #[test]
    fn a_pin_is_known_again_and_never_kept_readable() {
        assert!(Pin::choose("12345").is_err());
        let pin = Pin::choose("correct horse").unwrap();
        assert!(!pin.keep().contains("horse"));
        let pin = Pin::read(pin.keep());
        assert!(pin.is("correct horse").unwrap());
        assert!(!pin.is("correct horsf").unwrap());
        assert!(Pin::read("broken").is("x").is_err());
    }
}
