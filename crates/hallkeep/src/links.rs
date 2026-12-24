//! The links that only whoever is at the machine can make: to set Hallkeep up, and to give an owner a
//! new passkey. Each is shown once, and only its hash is stored.

use hallkeep_core::SignIns;
use hallkeep_keys::{RandomToken, TokenKind};
use hallkeep_signin::PublicAddress;
use hallkeep_store::{Owner, Recovery, Store};
use time::OffsetDateTime;

use crate::config::{AddressSetting, DatabaseSetting};

/// A new link to set Hallkeep up with, or None when that has been done.
pub async fn new_setup_link(
    store: &Store,
    address: &PublicAddress,
) -> Result<Option<String>, String> {
    let token = RandomToken::new(TokenKind::Setup)
        .map_err(|error| format!("{error} [{}]", error.code()))?;
    let hash = *token.hash().as_bytes();
    let added = store.add_setup_link(hash, OffsetDateTime::now_utc()).await;
    let added = added.map_err(|error| format!("{error} [{}]", error.code()))?;
    Ok(added.then(|| format!("{address}/setup/{}", token.expose())))
}

pub fn about_setup_link(link: &str) -> String {
    format!(
        "Set Hallkeep up at this address. The link works once, within an hour, and whoever has it becomes the owner:\n\n  {link}\n"
    )
}

pub async fn setup_link(
    database: &DatabaseSetting,
    address: &AddressSetting,
) -> Result<String, String> {
    let (url, address) = database
        .with(address)
        .map_err(|faults| faults.to_string())?;
    let store = open(&url).await?;
    match new_setup_link(&store, &address).await? {
        Some(link) => Ok(about_setup_link(&link)),
        None => Err("Hallkeep has been set up, so there is no setup link any more. An owner who lost their passkeys gets a new one with `hallkeep recover-owner`. [already_set_up]".to_owned()),
    }
}

pub async fn recover_owner(
    database: &DatabaseSetting,
    address: Option<&str>,
) -> Result<String, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let store = open(&url).await?;
    let coded = |error: hallkeep_store::Error| format!("{error} [{}]", error.code());
    let Some(installation) = store.installation().await.map_err(coded)? else {
        return Err("Hallkeep has not been set up, so there is no owner yet. Make the first with `hallkeep setup-link`. [not_set_up]".to_owned());
    };
    let token = RandomToken::new(TokenKind::Recovery)
        .map_err(|error| format!("{error} [{}]", error.code()))?;
    let hash = *token.hash().as_bytes();
    let made = store.add_recovery_link(address, hash, OffsetDateTime::now_utc());
    match made.await.map_err(coded)? {
        Recovery::Made(owner) => Ok(format!(
            "{} ({}) makes a new passkey at this address. The link works once, within an hour, for whoever has it. The audit log says that it was made:\n\n  {}/recover/{}\n",
            owner.name,
            owner.address,
            installation.issuer,
            token.expose()
        )),
        Recovery::Which(owners) => Err(which(&owners)),
    }
}

fn which(owners: &[Owner]) -> String {
    if owners.is_empty() {
        return "No organization has an owner who can sign in. [no_owner]".to_owned();
    }
    let list: String = owners
        .iter()
        .map(|owner| {
            format!(
                "\n  {}  {}, {}",
                owner.address, owner.name, owner.organization
            )
        })
        .collect();
    format!(
        "Say which owner with --address and one of these. Nothing was made. [owner_unclear]{list}"
    )
}

pub async fn open(url: &str) -> Result<Store, String> {
    let opened = Store::open(url).await;
    opened.map_err(|error| format!("{error} [{}]", error.code()))
}
