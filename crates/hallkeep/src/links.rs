//! What only whoever is at the machine can do for people. Links to set Hallkeep up, to give an owner a
//! new passkey, and for the first owner of another organization: each is shown once, and only its hash is
//! stored. And their word for whose an address is.

use hallkeep_cli::OrganizationToCreate;
use hallkeep_core::{
    Acting, Failure, NewLink, OrganizationId, SignIns, day_and_time, mail_address, plain_or, title,
};
use hallkeep_keys::{RandomToken, TokenKind};
use hallkeep_signin::PublicAddress;
use hallkeep_store::{Holder, NewOrganization, Owner, Recovery, Standing, Store, Vouched};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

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
    organization: Option<&str>,
) -> Result<String, String> {
    let address = address
        .map(|typed| typed_address("--address", typed))
        .transpose()?;
    let address = address.as_deref();
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let store = open(&url).await?;
    let coded = |error: hallkeep_store::Error| format!("{error} [{}]", error.code());
    let Some(installation) = store.installation().await.map_err(coded)? else {
        return Err("Hallkeep has not been set up, so there is no owner yet. Make the first with `hallkeep setup-link`. [not_set_up]".to_owned());
    };
    let token = RandomToken::new(TokenKind::Recovery)
        .map_err(|error| format!("{error} [{}]", error.code()))?;
    let hash = *token.hash().as_bytes();
    let made = store.add_recovery_link(address, organization, hash, OffsetDateTime::now_utc());
    match made.await.map_err(coded)? {
        Recovery::Made(owner) => Ok(format!(
            "{} ({}) makes a new passkey at this address. The link works once, within an hour, for whoever has it. The audit log says that it was made:\n\n  {}/recover/{}\n",
            owner.name,
            owner.address,
            installation.issuer,
            token.expose()
        )),
        Recovery::Which(owners) => Err(which(address, &owners)),
    }
}

fn which(address: Option<&str>, owners: &[Owner]) -> String {
    if owners.is_empty() {
        return "No organization has an owner who can sign in. [no_owner]".to_owned();
    }
    let list: String = owners
        .iter()
        .map(|owner| {
            format!(
                "\n  {}  {}, {} (--organization {})",
                owner.address, owner.name, owner.organization, owner.organization_name
            )
        })
        .collect();
    let has_it = |address: &str| {
        let mut owners = owners.iter();
        owners.any(|owner| owner.address.eq_ignore_ascii_case(address))
    };
    if let Some(address) = address.filter(|address| !has_it(address)) {
        return format!(
            "No owner is shown with {address}, and this makes links for owners alone. Nothing was made. Somebody who owns nothing is helped by an admin of their organization, who starts a recovery for them. If no admin there gets in, make a link for its owner, who can then do that. [owner_unclear]{list}"
        );
    }
    format!(
        "Say which owner with --address, and with --organization when several have the same address. Nothing was made. [owner_unclear]{list}"
    )
}

const NO_TITLE: &str = "The title has to be 1 to 200 characters on one line, without a mark that turns the direction of writing, a character that not every device can show or a letter with more marks over or under it than any writing has, and the short name 1 to 63 small letters, digits and hyphens, with no hyphen at either end. Give a short name with --name if none can be made of the title. Nothing was made. [value_wrong]";

/// Makes another organization, with a link that makes whoever has it its first owner. Whether anybody
/// signs in with the address already is not known here, so it is not said.
pub async fn create_organization(
    new: &OrganizationToCreate<DatabaseSetting>,
    json: bool,
) -> Result<String, String> {
    let owner = typed_address("--owner", &new.owner)?;
    let url = new.machine.alone().map_err(|faults| faults.to_string())?;
    let store = open(&url).await?;
    let coded = |error: hallkeep_store::Error| format!("{error} [{}]", error.code());
    let Some(installation) = store.installation().await.map_err(coded)? else {
        return Err("Hallkeep has not been set up. That makes the first organization: \"hallkeep setup-link\" prints a link for it. [not_set_up]".to_owned());
    };
    let token = RandomToken::new(TokenKind::Invitation)
        .map_err(|error| format!("{error} [{}]", error.code()))?;
    let wanted = NewOrganization {
        title: title(&new.title).map_err(|_| NO_TITLE.to_owned())?,
        name: new.name.clone(),
        owner: owner.clone(),
    };
    let link = NewLink {
        hash: *token.hash().as_bytes(),
        letter: None,
        handed: false,
    };
    let by = Acting::operator(OrganizationId::new());
    let made = store.create_organization(&by, &wanted, &link, OffsetDateTime::now_utc());
    let (organization, invitation) = made.await.map_err(|error| match Failure::from(error.clone()) {
        Failure::NameTaken => "There is an organization with this short name. Give another with --name. Nothing was made. [name_taken]".to_owned(),
        Failure::Invalid(_) => NO_TITLE.to_owned(),
        _ => coded(error),
    })?;
    let link = format!("{}/invitation/{}", installation.issuer, token.expose());
    let until = invitation.expires_at.format(&Rfc3339).unwrap_or_default();
    if json {
        let made = json!({
            "id": organization.id,
            "name": organization.name,
            "title": organization.title,
            "invitation": {
                "id": invitation.id,
                "address": invitation.address,
                "role": invitation.role.as_str(),
                "expires_at": until,
                "link": link,
            },
        });
        return Ok(format!("{made:#}"));
    }
    Ok(format!(
        "{title} is there, as {name}. Its first owner joins at this address. The link works once, until {day}, for whoever has it, so pass it on to {owner} and to nobody else:

  {link}

It is never shown again. If it is lost, a key for the new organization makes another: \"hallkeep key create --owner --organization {name}\", and with that key \"hallkeep invitation send-again {word}\".",
        title = organization.title,
        name = organization.name,
        day = until.get(..10).unwrap_or(&until),
        word = plain_or(&owner, "ADDRESS"),
    ))
}

/// An email address that somebody typed at the machine, as Hallkeep writes it. `at` is where they did.
pub fn typed_address(at: &str, typed: &str) -> Result<String, String> {
    mail_address(typed.trim()).map_err(|why| {
        format!(
            "{at} cannot be used. {why} {} Nothing was done. [value_wrong]",
            why.fix()
        )
    })
}

/// Takes the word of whoever is at the machine for whose an address is.
pub async fn vouch(
    database: &DatabaseSetting,
    address: &str,
    organization: Option<&str>,
    is_sure: bool,
    json: bool,
) -> Result<String, String> {
    let address = &typed_address("The address", address)?;
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let store = open(&url).await?;
    let vouched = store.vouch(address, organization, is_sure, OffsetDateTime::now_utc());
    let vouched = vouched
        .await
        .map_err(|error| format!("{error} [{}]", error.code()))?;
    let word = plain_or(address, "ADDRESS");
    match vouched {
        Vouched::Now(one, _) if json => Ok(as_json(address, &one, true, true)),
        Vouched::Before(one) if json => Ok(as_json(address, &one, true, false)),
        Vouched::Now(one, from) => Ok(format!(
            "{address} counts as the address of {} from now on.{}{} Apps are told it at the next sign-in. The audit log says that you vouched for it. To take it back: \"hallkeep vouch {word} --take-back\".",
            called(&one),
            from.map(|from| format!(" It does not count any more as that of {}, who is signed out.", called(&from))).unwrap_or_default(),
            one.gave_it_up_at.map(|at| format!(" They had said on {} that it is not theirs. If it was not them who asked you, take it back.", day_and_time(at))).unwrap_or_default(),
        )),
        Vouched::Would(one, from) => Err(format!(
            "{address} would count as the address of {}, in every organization and for every app that asks. {} Nobody has shown that it is theirs. Whoever reads the mail that comes there will be able to sign in as them. {}If you know that it is theirs, say so with --yes. Nothing was changed. [not_sure]",
            called(&one),
            source(&one),
            from.map(|from| format!("It counts now as the address of {}, who belongs to no organization any more, and would stop doing so. ", called(&from))).unwrap_or_default(),
        )),
        Vouched::Before(one) => Ok(format!(
            "{address} counted as the address of {} already. Nothing was changed.",
            called(&one)
        )),
        Vouched::Which(all) => {
            let list: String = all
                .iter()
                .map(|one| format!("\n  {}", called(one)))
                .collect();
            Err(format!(
                "Several people are shown with this address or gave it as theirs:{list}\nIt can be only one's. Say whose it is with --organization and the short name of an organization that only they belong to. Nothing was changed. [address_unclear]"
            ))
        }
        Vouched::Nobody => {
            let there = organization.map_or_else(
                || "Nobody who belongs to an organization".to_owned(),
                |name| format!("Nobody in an organization called {name}"),
            );
            Err(format!(
                "{there} has this address. It is one that an organization shows of them, that they were invited with, or that they typed when they set Hallkeep up. Nothing was changed. [address_not_found]"
            ))
        }
        Vouched::OnlyShown(all) => {
            let list: String = all
                .iter()
                .map(|one| {
                    format!(
                        "\n  {}, shown with it by {}",
                        called(one),
                        one.shown_by.join(", ")
                    )
                })
                .collect();
            Err(format!(
                "Only an organization shows this address, of somebody who belongs to others too, so it cannot be vouched for:{list}\nIts admins can change what it shows, and whoever reads the mail that comes there would be able to sign in as that person everywhere. To count, the address has to come from the person. Where Hallkeep sends mail they show it themselves: on the page about how they sign in, at /ways-in, they have a code sent to it. Without mail, an admin ends their membership with \"hallkeep person end\" and invites them again at this address, and they accept that as who they are. Nothing was changed. [address_only_shown]"
            ))
        }
        Vouched::Disabled(one) => Err(format!(
            "{address} counts as the address of {}, who belongs to no organization any more, but is disabled and so keeps it. If you know that it is somebody else's now, take it back with \"hallkeep vouch {word} --take-back\", and then vouch for it again. Nothing was changed. [address_of_somebody_disabled]",
            called(&one)
        )),
        Vouched::Another => Err(format!(
            "Somebody else has shown at this moment that {address} is theirs, so nothing was changed. If you know better, take it back with \"hallkeep vouch {word} --take-back\", and then vouch for it again. [address_taken]"
        )),
    }
}

/// For programs: whose address it is, or was, whether it counts as theirs now, and whether that is new. And
/// when they had said that it is not theirs, if they did.
fn as_json(address: &str, one: &Holder, counts: bool, changed: bool) -> String {
    let mut said = json!({
        "address": address,
        "person": { "name": one.name, "organizations": one.organizations },
        "counts": counts,
        "changed": changed,
    });
    if let (Some(at), Some(said)) = (one.gave_it_up_at, said.as_object_mut()) {
        let at = at.format(&Rfc3339).unwrap_or_default();
        said.insert("gave_it_up_at".to_owned(), json!(at));
    }
    format!("{said:#}")
}

/// Takes back that an address counts as somebody's.
pub async fn take_back(
    database: &DatabaseSetting,
    address: &str,
    json: bool,
) -> Result<String, String> {
    let address = &typed_address("The address", address)?;
    let url = database.alone().map_err(|faults| faults.to_string())?;
    let store = open(&url).await?;
    let taken = store
        .take_back_address(address, OffsetDateTime::now_utc())
        .await;
    let taken = taken.map_err(|error| format!("{error} [{}]", error.code()))?;
    taken.map_or_else(
        || Err(format!("{address} counts as nobody's address. Nothing was changed. [address_not_found]")),
        |one| {
            if json {
                return Ok(as_json(address, &one, false, true));
            }
            Ok(format!(
                "{address} does not count as the address of {} any more. They are signed out, and no link or code that is on its way there works. Apps are not told it from now on, but they keep what they wrote down before. The audit log says that you took it back.",
                called(&one)
            ))
        },
    )
}

/// Where the address of somebody comes from, for whoever is to give their word for it.
fn source(one: &Holder) -> String {
    if let Some(at) = one.gave_it_up_at {
        format!(
            "They said on {} that it is not theirs, when they joined another organization. So ask them, and nobody else, whether it is after all.",
            day_and_time(at)
        )
    } else if one.gave_it {
        "They typed it themselves, or accepted an invitation to it that an admin wrote.".to_owned()
    } else {
        format!(
            "They never gave it: only {} shows it of them, whose admins can change that at any time.",
            one.shown_by.join(", ")
        )
    }
}

/// Such as "Robin Vega (northwind: only owner, southwind: member)". Nobody gets in as an only owner after the
/// address is taken from them, so whoever reads this is to see it.
fn called(one: &Holder) -> String {
    let each = one.organizations.iter().zip(&one.standings);
    let each: Vec<_> = each
        .map(|(organization, standing)| format!("{organization}: {}", what_there(standing)))
        .collect();
    format!("{} ({})", one.name, each.join(", "))
}

fn what_there(standing: &Standing) -> String {
    if standing.has_left {
        return "has left".to_owned();
    }
    let roles = standing.roles.iter().map(|role| match role.as_str() {
        "owner" if standing.is_only_owner => "only owner",
        role => role,
    });
    let roles: Vec<_> = roles.collect();
    if roles.is_empty() {
        "member".to_owned()
    } else {
        roles.join(" and ")
    }
}

pub async fn open(url: &str) -> Result<Store, String> {
    let opened = Store::open(url).await;
    opened.map_err(|error| format!("{error} [{}]", error.code()))
}
