//! Sign-ins and passkeys: kept in the keyring of the system, given to the right site only.

mod keyring;
pub mod passkey;
mod pin;
pub mod vault;

pub use pin::Pin;

/// Bytes nobody can guess.
fn random<const N: usize>() -> anyhow::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)
        .map_err(|error| anyhow::anyhow!("this computer gives no random numbers: {error}"))?;
    Ok(bytes)
}
