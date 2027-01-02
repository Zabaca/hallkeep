//! The one question that Hallkeep asks DNS by itself: the text records at a name, to see whether an organization
//! set the one for its domain (ticket 42g).
//!
//! It goes to the name servers that the machine asks anyway. They are not trusted to be quick, short or right: the
//! whole of it is over in [`LASTS`], only the first [`RECORDS`] are read, and of those only text that is short
//! enough to be one of ours. Nothing of an answer is shown or written down.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::{DomainName, Found, NotAnswered, ReadsRecords};
use hallkeep_sign_up::Domains;
use hallkeep_store::{DOMAINS_DUE_AT_A_TIME, DueDomain, Store};
use hickory_resolver::config::{ResolveHosts, ResolverConfig, ResolverOpts};
use hickory_resolver::net::runtime::TokioRuntimeProvider;
use hickory_resolver::proto::rr::{RData, RecordType};
use hickory_resolver::system_conf::read_system_conf;
use hickory_resolver::{Resolver, TokioResolver};
use time::OffsetDateTime;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

/// How long one look takes at most, with its second try and the turn to TCP.
const LASTS: Duration = Duration::from_secs(5);
/// How long one name server has for one try.
const TRY: Duration = Duration::from_secs(2);
/// How many records at a name are read, and how long one of them is at most.
const RECORDS: usize = 20;
const LONGEST: usize = 512;
/// How often it is looked whether a domain's daily look is due, and how many are then asked about at once.
const ROUNDS_APART: Duration = Duration::from_secs(10 * 60);
const AT_ONCE: usize = 10;

#[derive(Clone)]
pub struct Records {
    domains: Domains,
    /// The name servers to ask in place of those of the machine, which are read at each look, since they can
    /// change while the program runs.
    instead: Option<Arc<TokioResolver>>,
}

impl Records {
    pub fn new(domains: Domains) -> Self {
        Self {
            domains,
            instead: None,
        }
    }

    fn resolver(&self) -> Option<Arc<TokioResolver>> {
        if let Some(resolver) = &self.instead {
            return Some(resolver.clone());
        }
        match built(read_system_conf()) {
            Ok(made) => Some(Arc::new(made)),
            Err(why) => {
                tracing::error!(
                    code = "no_name_server",
                    "No domain can be looked at: the name servers of this machine could not be read: {why}"
                );
                None
            }
        }
    }

    async fn ask(&self, name: &str) -> Result<Vec<String>, NotAnswered> {
        let resolver = self.resolver().ok_or(NotAnswered)?;
        // A whole name, so that nothing is added to it.
        let name = format!("{}.", name.trim_end_matches('.'));
        let found = timeout(LASTS, resolver.lookup(name, RecordType::TXT)).await;
        match found.map_err(|_| NotAnswered)? {
            Ok(found) => Ok(found
                .answers()
                .iter()
                .filter_map(|record| match &record.data {
                    RData::TXT(text) => Some(&text.txt_data),
                    _ => None,
                })
                .take(RECORDS)
                .filter_map(|parts| {
                    // A long text stands in several parts, which are one.
                    let length: usize = parts.iter().map(|part| part.len()).sum();
                    (length <= LONGEST).then(|| String::from_utf8(parts.concat()).ok())?
                })
                .collect()),
            Err(error) if error.is_no_records_found() => Ok(Vec::new()),
            Err(_) => Err(NotAnswered),
        }
    }
}

/// A resolver that keeps nothing, asks no list of the machine's own names, and tries each server twice.
fn built<E: std::fmt::Display>(
    said: Result<(ResolverConfig, ResolverOpts), E>,
) -> Result<TokioResolver, String> {
    let (config, mut options) = said.map_err(|why| why.to_string())?;
    options.timeout = TRY;
    options.attempts = 1;
    options.cache_size = 0;
    options.use_hosts_file = ResolveHosts::Never;
    let mut builder = Resolver::builder_with_config(config, TokioRuntimeProvider::default());
    *builder.options_mut() = options;
    builder.build().map_err(|why| why.to_string())
}

impl ReadsRecords for Records {
    fn texts<'a>(
        &'a self,
        name: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, NotAnswered>> + Send + 'a>> {
        Box::pin(self.ask(name))
    }

    fn is_for_anybody(&self, domain: &DomainName) -> bool {
        self.domains.is_for_anybody(domain.as_str())
    }
}

/// Looks by itself at each domain that was last looked at more than a day ago.
pub async fn keep_looking(store: &Store, records: &Records) {
    loop {
        // While all that were had are done with, there may be more.
        if look_at_those_due(store, records).await < DOMAINS_DUE_AT_A_TIME {
            sleep(ROUNDS_APART).await;
        }
    }
}

/// How many of those that are due were looked at.
async fn look_at_those_due(store: &Store, records: &Records) -> usize {
    let failed = |error: hallkeep_store::Error| {
        tracing::error!(code = error.code(), "a domain was not looked at: {error}");
    };
    let mut due = match store.domains_due().await {
        Ok(due) => due.into_iter(),
        Err(error) => {
            failed(error);
            return 0;
        }
    };
    let mut looked = 0;
    loop {
        let mut some = JoinSet::new();
        for one in due.by_ref().take(AT_ONCE) {
            let (store, records) = (store.clone(), records.clone());
            some.spawn(async move { look(&store, &records, &one).await });
        }
        if some.is_empty() {
            return looked;
        }
        for one in some.join_all().await {
            match one {
                Ok(()) => looked += 1,
                Err(error) => failed(error),
            }
        }
    }
}

async fn look(
    store: &Store,
    records: &Records,
    due: &DueDomain,
) -> Result<(), hallkeep_store::Error> {
    let Some(value) = store.domain_value(due).await? else {
        return Ok(());
    };
    let texts = records.texts(&due.domain.record()).await;
    let found = Found::among(texts.as_deref().map_err(|_| NotAnswered), &value);
    store
        .looked_daily(due, &value, found, OffsetDateTime::now_utc())
        .await
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;
    use std::net::{IpAddr, Ipv4Addr};

    use hickory_resolver::config::{ConnectionConfig, NameServerConfig, ProtocolConfig};
    use hickory_resolver::proto::op::{Message, ResponseCode};
    use hickory_resolver::proto::rr::Record;
    use hickory_resolver::proto::rr::rdata::TXT;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, UdpSocket};

    use super::*;

    /// What the name server of a test says to whoever asks it.
    #[derive(Clone)]
    enum Says {
        /// These records, each in the parts that are given.
        Texts(Vec<Vec<String>>),
        NoSuchName,
        Failed,
        Nothing,
        /// Bytes that are no answer.
        Rubbish,
        /// That it is too long for a packet, and then these over TCP.
        TooLong(Vec<Vec<String>>),
    }

    fn answer(asked: &[u8], says: &Says, over_tcp: bool) -> Option<Vec<u8>> {
        let asked = Message::from_vec(asked).ok()?;
        let query = asked.queries.first()?.clone();
        // Nothing is asked but the text records at the whole name.
        assert_eq!(query.query_type(), RecordType::TXT);
        assert_eq!(query.name().to_string(), "_hallkeep.lakeside.example.");
        let mut said = Message::response(asked.metadata.id, asked.metadata.op_code);
        said.metadata.recursion_available = true;
        said.add_query(query.clone());
        let texts = match says {
            Says::Texts(texts) => texts.clone(),
            Says::TooLong(texts) if over_tcp => texts.clone(),
            Says::TooLong(_) => {
                said.metadata.truncation = true;
                Vec::new()
            }
            Says::NoSuchName => {
                said.metadata.response_code = ResponseCode::NXDomain;
                Vec::new()
            }
            Says::Failed => {
                said.metadata.response_code = ResponseCode::ServFail;
                Vec::new()
            }
            Says::Nothing => return None,
            Says::Rubbish => return Some(vec![0xff; 40]),
        };
        for parts in texts {
            let parts = parts.into_iter().map(String::into_bytes);
            let data = RData::TXT(TXT::try_new(parts).ok()?);
            said.add_answer(Record::from_rdata(query.name().clone(), 60, data));
        }
        said.to_vec().ok()
    }

    /// One port for both. A number that is free for UDP can be another's for TCP, such as another test's.
    async fn both() -> (UdpSocket, TcpListener, u16) {
        for _ in 0..100 {
            let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let port = udp.local_addr().unwrap().port();
            match TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
                Ok(tcp) => return (udp, tcp, port),
                Err(error) => assert_eq!(error.kind(), ErrorKind::AddrInUse),
            }
        }
        panic!("no port is free for both")
    }

    /// A name server on this machine, and what asks it.
    async fn asking(says: Says) -> Records {
        let (udp, tcp, port) = both().await;
        let by_udp = says.clone();
        tokio::spawn(async move {
            let mut asked = [0; 512];
            while let Ok((length, from)) = udp.recv_from(&mut asked).await {
                if let Some(said) = answer(&asked[..length], &by_udp, false) {
                    udp.send_to(&said, from).await.unwrap();
                }
            }
        });
        tokio::spawn(async move {
            while let Ok((mut one, _)) = tcp.accept().await {
                let says = says.clone();
                tokio::spawn(async move {
                    while let Ok(length) = one.read_u16().await {
                        let mut asked = vec![0; usize::from(length)];
                        one.read_exact(&mut asked).await.unwrap();
                        let Some(said) = answer(&asked, &says, true) else {
                            continue;
                        };
                        let length = u16::try_from(said.len()).unwrap();
                        one.write_u16(length).await.unwrap();
                        one.write_all(&said).await.unwrap();
                    }
                });
            }
        });
        let connection = |protocol| {
            let mut connection = ConnectionConfig::new(protocol);
            connection.port = port;
            connection
        };
        let server = NameServerConfig::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            true,
            vec![
                connection(ProtocolConfig::Udp),
                connection(ProtocolConfig::Tcp),
            ],
        );
        let config = ResolverConfig::from_parts(None, Vec::new(), vec![server]);
        let said: Result<_, String> = Ok((config, ResolverOpts::default()));
        let mut records = Records::new(Domains::default());
        records.instead = Some(Arc::new(built(said).unwrap()));
        records
    }

    async fn texts(says: Says) -> Result<Vec<String>, NotAnswered> {
        let records = asking(says).await;
        records.texts("_hallkeep.lakeside.example").await
    }

    fn one(text: &str) -> Vec<String> {
        vec![text.to_owned()]
    }

    #[test]
    fn a_whole_ending_and_a_mail_service_are_for_anybody() {
        let records = Records::new(Domains::default());
        let is = |name| records.is_for_anybody(&DomainName::of(name).unwrap());
        for name in ["co.uk", "com.au", "gmail.com", "mail.gmail.com"] {
            assert!(is(name), "{name}");
        }
        assert!(!is("lakeside.co.uk"));
    }

    #[tokio::test]
    async fn the_text_records_are_read_and_a_long_one_is_one() {
        let parts = vec!["hallkeep-domain=".to_owned(), "abc".to_owned()];
        let said = Says::Texts(vec![one("v=spf1 -all"), parts]);
        let read = texts(said).await.unwrap();
        assert_eq!(read, ["v=spf1 -all", "hallkeep-domain=abc"]);
    }

    #[tokio::test]
    async fn no_such_name_is_no_record_and_a_failing_server_is_no_answer() {
        assert_eq!(texts(Says::NoSuchName).await, Ok(Vec::new()));
        assert_eq!(texts(Says::Texts(Vec::new())).await, Ok(Vec::new()));
        assert_eq!(texts(Says::Failed).await, Err(NotAnswered));
    }

    #[tokio::test]
    async fn a_server_that_says_nothing_or_rubbish_is_given_up_in_time() {
        for says in [Says::Nothing, Says::Rubbish] {
            let began = std::time::Instant::now();
            assert_eq!(texts(says).await, Err(NotAnswered));
            assert!(began.elapsed() < LASTS + Duration::from_secs(1));
        }
    }

    #[tokio::test]
    async fn the_daily_look_keeps_what_it_finds() {
        let fixture = hallkeep_store::testing::Fixture::create().await;
        let (database, store) = (&fixture.database, &fixture.store);
        database.run("DELETE FROM domains").await;
        let organization = fixture.a.organization.as_uuid();
        let sql = format!(
            "INSERT INTO domains (organization_id, domain, value, added_at)
            VALUES ('{organization}', 'lakeside.example', 'hallkeep-domain=1', now())"
        );
        database.run(sql).await;
        let records = asking(Says::Texts(vec![one("hallkeep-domain=1")])).await;
        assert_eq!(look_at_those_due(store, &records).await, 1);
        let kept = "SELECT found || ' ' || told_proven::text FROM domains";
        assert_eq!(database.value(kept).await, "here true");
        let said = "SELECT actor FROM audit_log WHERE kind = 'domain_proven'";
        assert_eq!(database.value(said).await, "system");
        // Not again for a day.
        assert_eq!(look_at_those_due(store, &records).await, 0);
    }

    #[tokio::test]
    async fn what_is_too_much_is_left_out() {
        let many: Vec<Vec<String>> = (0..30).map(|at| one(&format!("text {at}"))).collect();
        let read = texts(Says::TooLong(many)).await.unwrap();
        assert_eq!(read.len(), RECORDS);
        let long = vec!["x".repeat(255), "x".repeat(255), "x".repeat(3)];
        let read = texts(Says::Texts(vec![long, one("short")])).await;
        assert_eq!(read.unwrap(), ["short"]);
    }
}
