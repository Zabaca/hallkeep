//! `hallkeep serve`, from its settings to its end.

use std::io::{self, IsTerminal, Write};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::{LeaveDates, SignIns, Tokens};
use hallkeep_keys::KeyRing;
use hallkeep_signin::PublicAddress;
use hallkeep_store::{LockedOut, Store};
use time::OffsetDateTime;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{Notify, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tracing_subscriber::EnvFilter;
use zeroize::Zeroizing;

use crate::config::{LogFormat, ServeConfig, ServeSettings};
use crate::connections::most_open;
use crate::jobs::{self, Others, Places, beat::Letters};
use crate::keys::{Opened, StartError};
use crate::links::{about_setup_link, new_setup_link};
use crate::mail::{Mailer, Post};
use crate::outgoing::Outgoing;
use crate::provisioning::Readings;
use crate::proxies::Proxies;
use crate::records::{self, Records};
use crate::server::{self, LIMITS, Limits, Outside};

/// How often the salts are removed whose half minute is over.
const SALTS_EVERY: Duration = Duration::from_secs(10);
/// How often what has expired is removed.
const UPKEEP_EVERY: Duration = Duration::from_secs(10 * 60);

/// What is written to the log. The passkey library writes what visitors send at the level of errors.
const LOGGED: &str = "info,webauthn_rs=off,webauthn_rs_core=off";

pub async fn serve(settings: &ServeSettings) -> Result<String, String> {
    log(settings.log_format);
    let mut stop = signal(SignalKind::terminate()).map_err(|error| error.to_string())?;
    let ring = std::env::var(KeyRing::VARIABLE).ok().map(Zeroizing::new);
    let ring = ring.as_ref().map(|ring| ring.as_str());
    let config = settings.read(ring).map_err(|faults| faults.to_string())?;
    if let Some(warning) = config.ring_warning {
        tracing::warn!(code = warning.code(), "{warning}");
    }
    let told = async {
        tokio::select! {
            _ = stop.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
        tracing::info!("Hallkeep is stopping.");
    };
    tokio::pin!(told);
    // The database can take long to answer, and what is not done by then is not begun.
    let started = tokio::select! {
        started = start(config) => started?,
        () = &mut told => return Ok(STOPPED.to_owned()),
    };
    let Started {
        mut leaving,
        opened,
        address,
        listener,
        listening,
        setup_link,
        proxies,
        mailer,
        outgoing,
        letters_at_once,
        domains,
        open_connections,
    } = started;
    let store = opened.store();
    let records = Records::new(domains.clone());
    let set_up = Arc::new(Notify::new());
    let router = server::router(
        store,
        address,
        set_up.clone(),
        opened.keys(),
        opened.ring(),
        Outside {
            outgoing: outgoing.clone(),
            post: Arc::new(Post {
                mailer: mailer.clone(),
                ring: opened.ring(),
            }),
            domains,
        },
        LIMITS,
    );
    let mailing = store.with_mail(mailer.has_server());
    let work = Arc::new(jobs::With {
        store: mailing.clone(),
        ring: opened.ring(),
        keys: opened.keys(),
        mailer,
        outgoing,
        readings: Readings::default(),
    });
    if !work.mailer.has_server() {
        tracing::info!("Hallkeep has no mail server, so links are shown to be passed on.");
    }
    // So that it can be seen which copy has a newer one already, before that is the one that seals.
    tracing::info!(
        ring_keys = opened.ring().names().join(" "),
        "These ring keys are in the key ring, and the last one seals."
    );
    tracing::info!(%listening, "Hallkeep has started.");
    // Not in the log, which is often kept, and sent elsewhere.
    if let Some(link) = setup_link {
        let _ = writeln!(io::stdout(), "{}", about_setup_link(&link));
    }
    let limits = Limits {
        open: most_open(open_connections),
        ..LIMITS
    };
    let places = Places::of(letters_at_once);
    let mut letters = Letters::new(work.clone(), places);
    let mut others = Others::new(work, places);
    let came_from = move |from, request: &_| proxies.came_from(from, request);
    tokio::select! {
        () = server::run(listener, router, limits, came_from, told) => {}
        () = opened.keep_signing_keys(&set_up) => {}
        // It does not end, so it can only have broken, and then the whole program has.
        stopped = &mut leaving => {
            if let Err(broken) = stopped && broken.is_panic() {
                std::panic::resume_unwind(broken.into_panic());
            }
        }
        () = keep_clean(store) => {}
        () = records::keep_looking(store, &records) => {}
        () = forget_salts(store) => {}
        () = keep_lean(store) => {}
        () = say_who_is_locked_out(&mailing) => {}
        () = others.keep_doing() => {}
        () = letters.keep_sending() => {}
    }
    leaving.abort();
    let (sent, done, refused) = tokio::join!(
        timeout(LAST_WORDS, letters.write_down_what_was_sent()),
        timeout(LAST_WORDS, others.write_down_what_was_done()),
        timeout(LAST_WORDS, store.note_refused())
    );
    if sent.is_err() {
        tracing::warn!(
            "which codes and recovery links went out last could not be written down, so they are sent again"
        );
    }
    if done.is_err() {
        tracing::warn!(
            "what was done last could not be written down, so it is done again: some letters go out twice"
        );
    }
    // What was only counted until now would be lost.
    if !matches!(refused, Ok(Ok(()))) {
        tracing::warn!("how many tries were refused last could not be written to the audit log");
    }
    Ok(STOPPED.to_owned())
}

/// How long the end waits for that. Kubernetes stops waiting 5 seconds after the last request may end.
const LAST_WORDS: Duration = Duration::from_secs(3);

const STOPPED: &str = "Hallkeep has stopped.";

struct Started {
    /// Ends whoever's date of leaving comes, from before the first who asks is answered.
    leaving: JoinHandle<()>,
    opened: Opened,
    address: PublicAddress,
    listener: TcpListener,
    listening: SocketAddr,
    setup_link: Option<String>,
    proxies: Proxies,
    mailer: Mailer,
    outgoing: Outgoing,
    letters_at_once: usize,
    domains: hallkeep_sign_up::Domains,
    open_connections: Option<u32>,
}

/// A database that takes longer than this to be open is said to: on a slow machine the first start, which sets
/// it up, takes over 20 seconds.
const QUIET_FOR: Duration = Duration::from_secs(2);

/// Everything that can keep Hallkeep from starting.
async fn start(config: ServeConfig) -> Result<Started, String> {
    let mut opening = std::pin::pin!(Opened::open(&config.database_url, config.ring));
    let opened = tokio::select! {
        opened = &mut opening => opened,
        () = sleep(QUIET_FOR) => {
            tracing::info!(
                "Setting up the database, or waiting for it to answer. The first start can take a minute."
            );
            opening.await
        }
    };
    let said = |error: StartError| format!("{error} [{}]", error.code());
    let opened = opened.map_err(said)?.with_connections(config.connections);
    let opened = opened
        .await
        .map_err(said)?
        .with_letters_a_day(config.letters_a_day)
        .with_sign_up_letters(config.sign_ups.letters_a_day);
    let store = opened.store();
    same_address(store, &config.address).await?;
    // Whoever's date came while Hallkeep was off is ended before anybody is answered, as far as that is soon
    // done. Many take longer, and one organization that is stuck does not keep the others waiting.
    let (caught_up, done) = oneshot::channel();
    let leaving = tokio::spawn(keep_leaving(store.clone(), caught_up));
    let _ = timeout(START_WAITS, done).await;
    say_who_is_still_due(store).await;
    // So that the first who asks finds keys. What goes wrong is tried again, and is said then.
    let _ = opened.rotate_signing_keys(OffsetDateTime::now_utc()).await;
    let listener = TcpListener::bind(config.listen).await.map_err(|error| {
        format!(
            "Hallkeep cannot listen on {} ({}). Set HALLKEEP_LISTEN to an address and port of this machine that nothing else uses. [listen_failed]",
            config.listen,
            error.kind()
        )
    })?;
    let listening = listener.local_addr().map_err(|error| error.to_string())?;
    let setup_link = new_setup_link(store, &config.address).await?;
    Ok(Started {
        leaving,
        opened,
        address: config.address,
        listener,
        listening,
        setup_link,
        proxies: config.proxies,
        mailer: config.mailer,
        outgoing: config.outgoing,
        letters_at_once: config.letters_at_once,
        domains: config.sign_ups.domains,
        open_connections: config.open_connections,
    })
}

fn log(format: LogFormat) {
    let builder = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(LOGGED))
        .with_ansi(io::stderr().is_terminal())
        .with_writer(io::stderr);
    match format {
        LogFormat::Text => builder.init(),
        LogFormat::Json => builder.json().init(),
    }
}

/// Starting with another address than the one that was set up would break every app and passkey.
async fn same_address(store: &Store, given: &PublicAddress) -> Result<(), String> {
    let installation = store.installation().await;
    let installation = installation.map_err(|error| format!("{error} [{}]", error.code()))?;
    match installation {
        Some(made) if made.issuer != given.as_str() => Err(format!(
            "This Hallkeep was set up at {}, which is permanent: passkeys and apps are tied to it. The settings say {given}. Set HALLKEEP_PUBLIC_ADDRESS to the first, or give a database that has not been set up. [public_address_changed]",
            made.issuer
        )),
        _ => Ok(()),
    }
}

/// Whoever has a copy of the database and an old refresh token makes the next one with its salt. So a
/// salt goes within seconds of the time it is for, and not with the rest of the upkeep.
async fn forget_salts(store: &Store) {
    loop {
        if let Err(error) = store.forget_salts(OffsetDateTime::now_utc()).await {
            tracing::error!(code = error.code(), "{error}");
        }
        sleep(SALTS_EVERY).await;
    }
}

/// How often the connections that nothing needed are closed: as long as the library lets one be idle.
const SPARE_EVERY: Duration = Duration::from_secs(10 * 60);

async fn keep_lean(store: &Store) {
    loop {
        sleep(SPARE_EVERY).await;
        store.let_go_of_spare_connections().await;
    }
}

/// How often it is looked whether somebody's date has come, and after that did not work, how much later.
const LEAVING_EVERY: Duration = Duration::from_secs(1);
const LEAVING_AGAIN: Duration = Duration::from_secs(10);

/// The longest that a start waits for those whose date of leaving has come.
const START_WAITS: Duration = Duration::from_secs(30);

/// Ends whoever's date of leaving comes, a round after the other. `caught_up` is told the first time that there
/// is nobody left who can be ended now.
async fn keep_leaving(store: Store, caught_up: oneshot::Sender<()>) {
    let (mut caught_up, mut ended) = (Some(caught_up), 0);
    loop {
        let wait = match store.end_who_is_due().await {
            Ok(0) => LEAVING_EVERY,
            Ok(more) => {
                ended += more;
                if ended < SAID_AT_ONCE {
                    continue;
                }
                Duration::ZERO
            }
            // Only what fails is left.
            Err(error) => {
                tracing::error!(code = error.code(), "{error}");
                LEAVING_AGAIN
            }
        };
        if ended > 0 {
            tracing::info!(ended, "people whose date of leaving had come were ended");
            ended = 0;
        }
        if !wait.is_zero() {
            if let Some(caught_up) = caught_up.take() {
                // Nobody listens any more when the start has waited long enough.
                let _ = caught_up.send(());
            }
            sleep(wait).await;
        }
    }
}

/// Of so many that were ended one line of the log tells, while there are more.
const SAID_AT_ONCE: usize = 500;

async fn say_who_is_still_due(store: &Store) {
    match store.due_to_leave().await {
        Ok(0) => {}
        Ok(due) => tracing::warn!(
            due,
            "people whose date of leaving has come are not ended yet. Hallkeep goes on with them while it answers."
        ),
        Err(error) => tracing::error!(code = error.code(), "{error}"),
    }
}

/// Says once which organizations no owner gets into, such as after the mail server was taken away where
/// only a code by email is taken. It holds up no start, and does not end.
async fn say_who_is_locked_out(store: &Store) {
    match store.locked_out().await {
        Ok(found) => {
            let (broken, others): (Vec<_>, Vec<_>) =
                found.into_iter().partition(|one| one.by_broken_rules);
            if !others.is_empty() {
                tracing::warn!(
                    code = "owner_locked_out",
                    organizations = some_of(&others),
                    "No owner of these organizations has what their sign-in rules ask for. A code by email counts only while Hallkeep has a mail server. Set one up, or make a link for an owner with \"hallkeep recover-owner\"."
                );
            }
            if !broken.is_empty() {
                tracing::warn!(
                    code = "rules_let_nobody_in",
                    organizations = some_of(&broken),
                    "Nobody gets into these organizations, because their sign-in rules cannot be met or read. Make a key with \"hallkeep key create --owner\", and set them with \"hallkeep rules change\"."
                );
            }
        }
        Err(error) => tracing::error!(code = error.code(), "{error}"),
    }
    std::future::pending().await
}

/// The first of them, and how many more there are.
fn some_of(all: &[LockedOut]) -> String {
    const NAMED: usize = 10;
    let names: Vec<_> = all.iter().map(|one| one.organization.as_str()).collect();
    let named = names.iter().take(NAMED).copied().collect::<Vec<_>>();
    match names.len().saturating_sub(NAMED) {
        0 => named.join(", "),
        more => format!("{} and {more} more", named.join(", ")),
    }
}

async fn keep_clean(store: &Store) {
    loop {
        if let Err(error) = store.remove_expired().await {
            tracing::error!(code = error.code(), "{error}");
        }
        match store.remove_ended().await {
            Ok(gone) => {
                for organization in gone {
                    tracing::info!(%organization, "an organization that ended more than 30 days ago was removed, with all that it had");
                }
            }
            Err(error) => tracing::error!(
                code = error.code(),
                "what an organization had that ended could not be removed: {error}"
            ),
        }
        if let Err(error) = store.read_logs_further().await {
            tracing::error!(code = error.code(), "{error}");
        }
        match store.remove_old_entries().await {
            Ok(0) => {}
            Ok(removed) => tracing::info!(removed, "old entries of the audit log were removed"),
            Err(error) => tracing::error!(code = error.code(), "{error}"),
        }
        sleep(UPKEEP_EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_are_named_and_the_others_counted() {
        let some = |count: u8| {
            let one = |at| LockedOut {
                organization: format!("org-{at}"),
                by_broken_rules: false,
            };
            some_of(&(1..=count).map(one).collect::<Vec<_>>())
        };
        assert_eq!(some(2), "org-1, org-2");
        assert!(some(10).ends_with("org-9, org-10"));
        assert!(some(12).ends_with("org-9, org-10 and 2 more"));
    }
}
