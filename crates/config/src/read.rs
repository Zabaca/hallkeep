//! Reads a file, and says everything that is wrong with it at once, each with its line and what to
//! write in its place.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hallkeep_core::provisioning::{Changes, Closing, ExternalIds, FindsByAddress};
use hallkeep_core::{
    AppId, At, Effort, Holder, MOST_SIGN_UP_DOMAINS, MembershipId, Method, NoAddress, Role,
    RulesChange, SamlCertificate, SamlConnection, SamlNaming, SamlNamingChange, Spot,
    TheirCertificate, Wanted, WantedAccess, WantedApp, WantedAppRole, WantedFrontCheck,
    WantedGroup, WantedLook, WantedOpenedApp, WantedOrganization, WantedPerson, WantedProvisioning,
    WantedRole, WantedRules, WantedSaml, WantedSignUp, Who, mail_address,
};
use toml::Spanned;
use toml::de::{DeTable, DeValue};
use toml_parser::Source;
use toml_parser::lexer::TokenKind;

use crate::names::nearest;
use crate::shape::{self, Takes, WAYS};
use crate::templates::{self, Filled, FilledSaml, NotMade};
use crate::values::{self, FEWER_ADDRESSES, FEWER_NETWORKS, MOST_ADDRESSES, MOST_NETWORKS, twice};
use crate::{LONGEST, LONGEST_NAME};

mod doubts;
mod outside;

pub use doubts::{Doubt, Doubted};
pub(crate) mod saml;

/// How many faults are told, with the first in the file before the others. The rest are counted.
const TOLD: usize = 20;
/// How many are kept to choose the first from. A file can have a fault for every few letters.
const KEPT: usize = 1000;
/// How many bytes are counted at most to say in which column something is.
const BLOCK: usize = 256;
const SPLIT: &str = "Split it into several files: each can set its own part of the organization.";
/// Tables in a file, which take more than anything else in it. A file of the greatest length with nothing but small groups has 35,000 (docs/numbers.md).
const MOST_TABLES: usize = 70_000;
/// Words, signs and ends of lines. People with a role each in an app, on one line,
/// are 300,000.
const MOST_PIECES: usize = 400_000;

/// What kind of fault it is. A code never changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    TooLong,
    NotToml,
    SettingUnknown,
    SettingMissing,
    ValueWrong,
    NamedTwice,
    /// A secret stands in the file itself.
    SecretInFile,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TooLong => "file_too_long",
            Self::NotToml => "file_not_toml",
            Self::SettingUnknown => "setting_unknown",
            Self::SettingMissing => "setting_missing",
            Self::ValueWrong => "value_wrong",
            Self::NamedTwice => "named_twice",
            Self::SecretInFile => "secret_in_file",
        }
    }
}

/// One thing that is wrong with a file. It never repeats a value, which could be a secret in the wrong
/// place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub spot: Spot,
    /// The setting, such as `apps.wiki.access`.
    pub at: String,
    pub code: Code,
    pub detail: String,
    pub fix: String,
}

/// What is wrong with a file: the first few, and how many there are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Faults {
    pub first: Vec<Fault>,
    pub count: usize,
    /// What is wrong beside these unless it is there already, which only whoever can look knows.
    pub doubted: Option<Box<Doubted>>,
}

/// A file without a fault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// What it asks for, but for the secrets that it refers to.
    pub wanted: Wanted,
    pub secrets: Vec<SecretRef>,
    /// Those of apps that use SAML, in the order in which each app has them.
    pub certificates: Vec<CertificateText>,
    /// Those that the other servers of outside logins sign with, in the same way.
    pub their_certificates: Vec<CertificateText>,
    /// What is taken only where it is there already.
    pub doubts: Vec<Doubt>,
}

/// A certificate in a file, as it stands there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertificateText {
    /// Its place, such as `apps.wiki.saml.certificates[0]`.
    pub at: String,
    pub spot: Spot,
    /// The app, by its short name, or the outside login as the file names it.
    pub of: String,
    pub text: String,
}

/// Where a secret is kept that a file does not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretRef {
    /// The setting it is for, such as `apps.wiki.secret`.
    pub at: String,
    pub spot: Spot,
    pub from: Kept,
    pub kind: SecretKind,
    /// The app, by its short name.
    pub app: String,
}

/// On the machine of whoever makes the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    Variable(String),
    File(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SecretKind {
    App,
    ProxyKey,
}

impl SecretKind {
    /// What such a secret begins with.
    pub fn begins(self) -> &'static str {
        match self {
            Self::App => "hk_app_",
            Self::ProxyKey => "hk_proxy_",
        }
    }
}

impl File {
    /// Puts the hash of a secret where the file refers to it, and of one that nobody knows where a
    /// secret may be needed and the file has none. And each certificate into its app: one for which there is
    /// none is left out, so whoever calls this has said before what is wrong with it.
    pub fn with_hashes(
        mut self,
        hash: impl Fn(&SecretRef) -> Option<[u8; 32]>,
        mut unknown: impl FnMut(SecretKind) -> [u8; 32],
        certificate: impl Fn(&CertificateText) -> Option<SamlCertificate>,
        theirs: impl Fn(&CertificateText) -> Option<TheirCertificate>,
    ) -> Wanted {
        let mut certificates: HashMap<_, Vec<_>> = HashMap::new();
        for one in &self.certificates {
            let of_app = certificates.entry(&*one.of).or_default();
            of_app.extend(certificate(one));
        }
        for login in &mut self.wanted.outside_logins {
            let called = login.called.text();
            if let Some(all) = &mut login.saml.certificates {
                let own = self.their_certificates.iter();
                let own = own.filter(|one| one.of == called);
                all.is = own.filter_map(&theirs).collect();
            }
        }
        let secrets = self.secrets.iter();
        let secrets: HashMap<_, _> = secrets.map(|one| ((&*one.app, one.kind), one)).collect();
        let of = |app: &str, kind| {
            let secret = secrets.get(&(app, kind))?;
            Some(At {
                spot: secret.spot,
                is: hash(secret)?,
            })
        };
        for app in &mut self.wanted.apps {
            app.secret = of(&app.name, SecretKind::App);
            app.unknown_secret = unknown(SecretKind::App);
            let saml = app.saml.as_mut();
            if let Some(all) = saml.and_then(|saml| saml.certificates.as_mut()) {
                all.is = certificates.remove(&*app.name).unwrap_or_default();
            }
            if let Some(front_check) = &mut app.front_check {
                front_check.proxy_key = of(&app.name, SecretKind::ProxyKey);
                front_check.unknown_key = unknown(SecretKind::ProxyKey);
            }
        }
        self.wanted
    }
}

/// Reads the text of a file. `name` is what it is called, and `issuer` where Hallkeep is, when that is
/// known.
pub fn read(text: &str, name: &str, issuer: Option<&str>) -> Result<File, Faults> {
    read_within(text, name, issuer, &mut Effort::unlimited())
}

/// The same with an end to how much work goes into it, for a file that someone else sent. Each letter is
/// looked at a few times, however the file is made.
pub fn read_within(
    text: &str,
    name: &str,
    issuer: Option<&str>,
    effort: &mut Effort,
) -> Result<File, Faults> {
    let mut reader = Reader {
        text,
        lines: Vec::new(),
        letters: Vec::new(),
        effort,
        issuer,
        faults: Vec::new(),
        count: 0,
        secrets: Vec::new(),
        certificates: Vec::new(),
        their_certificates: Vec::new(),
        doubts: Vec::new(),
    };
    reader.name(name);
    if text.len() > LONGEST {
        reader.fault(
            Spot { line: 1, column: 1 },
            "",
            Code::TooLong,
            format!("The file is longer than {} MiB.", LONGEST / 1024 / 1024),
            SPLIT,
        );
        return Err(reader.told());
    }
    let ends = text.match_indices('\n').map(|(at, _)| at + 1);
    reader.lines = std::iter::once(0).chain(ends).collect();
    let mut before = 0;
    let blocks = text.as_bytes().chunks(BLOCK).map(|block| {
        let all = before;
        before += letters(block);
        all
    });
    reader.letters = blocks.collect();
    // For what is wrong at the very end.
    reader.letters.push(before);
    if let Some(at) = too_much(text) {
        let spot = reader.spot(at);
        reader.fault(
            spot,
            "",
            Code::TooLong,
            format!(
                "There is more in the file than Hallkeep reads at once: up to here {MOST_TABLES} tables or {MOST_PIECES} words, signs and line ends. A dot in the name of a setting begins a table too."
            ),
            SPLIT,
        );
        return Err(reader.told());
    }
    let table = match DeTable::parse(text) {
        Ok(table) => table,
        Err(error) => {
            let at = error.span().map_or(0, |span| span.start);
            let spot = reader.spot(at);
            reader.fault(
                spot,
                "",
                Code::NotToml,
                format!(
                    "The file stops being TOML here: {}.",
                    one_line(error.message())
                ),
                "Correct it here. Text is in quotes, a table begins with its name in square brackets, such as [apps.wiki], and each setting is a line of its own: title = \"Wiki\".",
            );
            return Err(reader.told());
        }
    };
    let wanted = reader.whole(table.get_ref(), name);
    // They were read by kind, and are told in the order of the file.
    reader.doubts.sort_by_key(|doubt| doubt.fault.spot);
    if reader.effort.is_over() {
        reader.faults.clear();
        reader.doubts.clear();
        reader.count = 0;
        let start = Spot { line: 1, column: 1 };
        let detail = "It takes too long to read all that is in the file.";
        reader.fault(start, "", Code::TooLong, detail, SPLIT);
    }
    if reader.count > 0 {
        let doubts = std::mem::take(&mut reader.doubts);
        let doubted = (!doubts.is_empty()).then(|| Box::new(Doubted { wanted, doubts }));
        return Err(Faults {
            doubted,
            ..reader.told()
        });
    }
    Ok(File {
        wanted,
        secrets: reader.secrets,
        certificates: reader.certificates,
        their_certificates: reader.their_certificates,
        doubts: reader.doubts,
    })
}

/// Where a file has more in it than is read, by its parts and not by its length. It is looked at piece by
/// piece, and nothing is kept.
fn too_much(text: &str) -> Option<usize> {
    let (mut tables, mut pieces) = (0, 0);
    let mut begins_line = true;
    for piece in Source::new(text).lex() {
        let kind = piece.kind();
        if matches!(kind, TokenKind::Whitespace | TokenKind::Comment) {
            continue;
        }
        pieces += 1;
        tables += usize::from(match kind {
            TokenKind::Dot | TokenKind::LeftCurlyBracket => true,
            TokenKind::LeftSquareBracket => begins_line,
            _ => false,
        });
        if tables > MOST_TABLES || pieces > MOST_PIECES {
            return Some(piece.span().start());
        }
        begins_line = kind == TokenKind::Newline;
    }
    None
}

/// The words of the parser, which can have a line break or a letter of the file in them.
fn one_line(message: &str) -> String {
    let seen = |letter: char| !letter.is_control();
    let line: String = message.lines().collect::<Vec<_>>().join(", ");
    line.chars()
        .filter(|letter| seen(*letter))
        .take(200)
        .collect()
}

type Value<'a> = &'a Spanned<DeValue<'a>>;

/// What a template made of the blanks, by the way in which it connects the app.
enum OfTemplate {
    Oidc(Filled<'static>),
    Saml(FilledSaml<'static>),
}

/// What a template says of an app that uses SAML, as a file would say it. It is held to the rules of
/// one that is written, by the server, where those rules are.
pub(crate) fn of_saml_template(spot: Spot, of: &FilledSaml<'_>) -> Box<WantedApp> {
    let SamlConnection {
        id,
        addresses,
        naming,
        attributes,
        // As of a file that says nothing of them.
        certificates: _,
        checks_requests: _,
        signed: _,
        answers_anyway: _,
    } = of.connection.clone();
    let SamlNaming {
        format,
        from,
        within,
        meant_for,
    } = naming;
    let naming = SamlNamingChange {
        format: Some(format),
        from: Some(from),
        within: within.map(Some),
        meant_for: meant_for.map(Some),
    };
    let saml = WantedSaml {
        spot,
        id: Some(At { spot, is: id }),
        addresses: Some(At {
            spot,
            is: addresses,
        }),
        naming: Some(At { spot, is: naming }),
        attributes: Some(At {
            spot,
            is: attributes,
        }),
        ..WantedSaml::default()
    };
    Box::new(WantedApp {
        spot,
        template: Some(of.template.name.clone()),
        title: Some(of.template.title.clone()),
        launch_address: of.launch_address.clone(),
        needs_full_name: of.needs_full_name.then_some(true),
        saml: Some(Box::new(saml)),
        ..WantedApp::default()
    })
}

/// A value that a template says, at the place where the template is named.
trait Says {
    fn says<T>(&self, is: T) -> At<T>;
}

impl<F> Says for At<F> {
    fn says<T>(&self, is: T) -> At<T> {
        At {
            spot: self.spot,
            is,
        }
    }
}

/// One table of the file.
struct Part<'a> {
    /// Where it is, such as `apps.wiki`.
    at: String,
    spot: Spot,
    /// Its section in the shape, such as `apps.*`.
    section: &'static str,
    left: BTreeMap<&'a str, (Spot, Value<'a>)>,
}

struct Reader<'t> {
    text: &'t str,
    /// Where each line begins.
    lines: Vec<usize>,
    /// How many letters there are before each block of so many bytes. A line can be as long as the file,
    /// with something to say of each of its letters.
    letters: Vec<usize>,
    effort: &'t mut Effort,
    issuer: Option<&'t str>,
    faults: Vec<Fault>,
    count: usize,
    secrets: Vec<SecretRef>,
    certificates: Vec<CertificateText>,
    their_certificates: Vec<CertificateText>,
    doubts: Vec<Doubt>,
}

/// The rule, where empty text stands for none.
fn or_empty<T: Default>(
    rule: impl FnOnce(&str) -> values::Read<T>,
) -> impl FnOnce(&str) -> values::Read<T> {
    |text| match text {
        "" => Ok(T::default()),
        text => rule(text),
    }
}

/// How many letters begin in some bytes.
fn letters(bytes: &[u8]) -> usize {
    let goes_on = |byte: &&u8| **byte & 0b1100_0000 == 0b1000_0000;
    bytes.len() - bytes.iter().filter(goes_on).count()
}

/// The place of something in a table. An empty one is the file itself.
fn within(at: &str, name: &str) -> String {
    let name = shown(name);
    if at.is_empty() {
        name
    } else {
        format!("{at}.{name}")
    }
}

/// A name as it stands in the file, and not more of it than a name can be.
fn shown(name: &str) -> String {
    let plain = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-');
    let short: String = name.chars().take(100).collect();
    if !short.is_empty() && short.chars().all(plain) {
        return short;
    }
    let seen = short.chars().map(|letter| {
        let hidden = letter != ' ' && (letter.is_control() || hallkeep_core::is_unseen(letter));
        if hidden { '\u{fffd}' } else { letter }
    });
    format!("\"{}\"", seen.collect::<String>())
}

fn kind_of(value: &DeValue<'_>) -> &'static str {
    match value {
        DeValue::String(_) => "text",
        DeValue::Integer(_) | DeValue::Float(_) => "a number",
        DeValue::Boolean(_) => "true or false",
        DeValue::Datetime(_) => "a time",
        DeValue::Array(_) => "a list",
        DeValue::Table(_) => "a table",
    }
}

/// A secret of Hallkeep's in something that is shown and kept.
fn has_secret(text: &str) -> bool {
    ["hk_app_", "hk_proxy_", "hk_key_"]
        .iter()
        .any(|begins| text.contains(begins))
}

impl<'t> Reader<'t> {
    fn fault(
        &mut self,
        spot: Spot,
        at: &str,
        code: Code,
        detail: impl Into<String>,
        fix: impl Into<String>,
    ) {
        self.count += 1;
        if self.faults.len() < KEPT {
            self.faults.push(Fault {
                spot,
                at: at.to_owned(),
                code,
                detail: detail.into(),
                fix: fix.into(),
            });
        }
    }

    fn wrong<T>(
        &mut self,
        spot: Spot,
        at: &str,
        detail: impl Into<String>,
        fix: impl Into<String>,
    ) -> Option<T> {
        self.fault(spot, at, Code::ValueWrong, detail, fix);
        None
    }

    fn told(mut self) -> Faults {
        self.faults.sort_by_key(|fault| fault.spot);
        self.faults.truncate(TOLD);
        Faults {
            first: self.faults,
            count: self.count,
            doubted: None,
        }
    }

    /// The line and the column of a byte.
    fn spot(&mut self, at: usize) -> Spot {
        let line = self.lines.partition_point(|begins| *begins <= at).max(1);
        let begins = self.lines.get(line - 1).copied().unwrap_or(0);
        let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
        let column = self.letters_before(at) - self.letters_before(begins) + 1;
        Spot {
            line: count(line),
            column: count(column),
        }
    }

    fn letters_before(&mut self, at: usize) -> usize {
        let block = at / BLOCK;
        let part = self.text.as_bytes().get(block * BLOCK..at);
        self.effort.spend(part.map_or(0, <[u8]>::len) / BLOCK);
        let before = self.letters.get(block).copied().unwrap_or(0);
        before + part.map_or(0, letters)
    }

    fn spot_of<T>(&mut self, of: &Spanned<T>) -> Spot {
        self.spot(of.span().start)
    }

    fn name(&mut self, name: &str) {
        let length = name.chars().count();
        // One that is kept beside what it sets has to be found again.
        if values::title_kept(name).is_err() || length > LONGEST_NAME || has_secret(name) {
            self.fault(
                Spot { line: 1, column: 1 },
                "",
                Code::ValueWrong,
                format!(
                    "The file's own name has to be one line of 1 to {LONGEST_NAME} characters."
                ),
                "Call it something like hallkeep.toml.",
            );
        }
    }

    fn whole(&mut self, table: &DeTable<'_>, name: &str) -> Wanted {
        let start = Spot { line: 1, column: 1 };
        let mut file = self.part(table, "", String::new(), start);
        let organization = self.table(&mut file, "organization", "organization");
        let organization = organization.map(|part| self.organization(part));
        let rules = self.table(&mut file, "rules", "rules");
        let rules = rules.map(|part| self.rules(part));
        let roles = self.table(&mut file, "roles", "roles");
        let roles = roles.map(|part| self.roles(part)).unwrap_or_default();
        let groups = self.named(&mut file, "groups", "groups.*");
        let groups = groups
            .into_iter()
            .filter_map(|(name, part)| self.group(name, part));
        let mut groups: Vec<_> = groups.collect();
        let apps = self.named(&mut file, "apps", "apps.*");
        let apps = apps
            .into_iter()
            .filter_map(|(name, part)| self.app(name, part));
        let mut apps: Vec<_> = apps.collect();
        self.names_before("groups", &groups, |one| (&one.name, &one.renamed_from));
        self.names_before("apps", &apps, |one| (&one.name, &one.renamed_from));
        let opened = self.named(&mut file, "opened_apps", "opened_apps.*");
        let mut ids = BTreeSet::new();
        let mut opened_apps = Vec::new();
        for (name, part) in opened {
            let (at, spot) = (part.at.clone(), part.spot);
            let Some(app) = self.opened_app(name, part) else {
                continue;
            };
            // An id is the same in capitals.
            if !ids.insert(app.app) {
                let detail = "This app is in the file before.";
                self.fault(spot, &at, Code::NamedTwice, detail, "Leave it out here.");
            }
            opened_apps.push(app);
        }
        let people = self.named(&mut file, "people", "people.*");
        let people = people
            .into_iter()
            .filter_map(|(name, part)| self.person(name, part));
        let mut people: Vec<_> = people.collect();
        let outside_logins = self.outside_logins(&mut file);
        self.done(file);
        people.sort_by_key(|one| one.spot);
        // The parser has them by name, and whoever reads a plan has the file beside it.
        groups.sort_by_key(|one| one.spot);
        apps.sort_by_key(|one| one.spot);
        Wanted {
            file: name.to_owned(),
            allow_remove: false,
            takes_over: None,
            let_go: false,
            once: false,
            without_ids: false,
            organization,
            rules,
            roles,
            groups,
            apps,
            opened_apps,
            people,
            outside_logins,
        }
    }

    /// Somebody's first and last name. The heading says who.
    fn person(&mut self, name: &str, mut part: Part<'_>) -> Option<WantedPerson> {
        let who = self.read_who(&part.at, part.spot, name)?;
        let given_name = self.kept(&mut part, "given_name", or_empty(values::title_kept));
        let family_name = self.kept(&mut part, "family_name", or_empty(values::title_kept));
        let spot = part.spot;
        self.done(part);
        Some(WantedPerson {
            spot,
            who,
            given_name: given_name.map(|one| one.is),
            family_name: family_name.map(|one| one.is),
        })
    }

    fn part<'a>(
        &mut self,
        table: &'a DeTable<'a>,
        section: &'static str,
        at: String,
        spot: Spot,
    ) -> Part<'a> {
        let mut left = BTreeMap::new();
        for (name, value) in table {
            if !self.effort.spend(1) {
                break;
            }
            left.insert(name.get_ref().as_ref(), (self.spot_of(name), value));
        }
        Part {
            left,
            at,
            spot,
            section,
        }
    }

    /// A table in another.
    fn table<'a>(
        &mut self,
        part: &mut Part<'a>,
        name: &str,
        section: &'static str,
    ) -> Option<Part<'a>> {
        let (spot, value) = part.left.remove(name)?;
        let at = within(&part.at, name);
        let Some(table) = value.get_ref().as_table() else {
            let detail = format!(
                "This is {}, and it has to be a table.",
                kind_of(value.get_ref())
            );
            let example = shape::settings(section).first().map_or("", |one| one.name);
            return self.wrong(
                spot,
                &at,
                detail,
                format!(
                    "Begin it with a line [{at}], and put its settings below, such as {example}."
                ),
            );
        };
        Some(self.part(table, section, at, spot))
    }

    /// Each table under a name of its own, such as those in `apps`.
    fn named<'a>(
        &mut self,
        part: &mut Part<'a>,
        name: &str,
        section: &'static str,
    ) -> Vec<(&'a str, Part<'a>)> {
        let Some((spot, value)) = part.left.remove(name) else {
            return Vec::new();
        };
        let called = if name == "outside_logins" {
            "its title in quotes"
        } else {
            "its short name"
        };
        let Some(table) = value.get_ref().as_table() else {
            let detail = format!(
                "This is {}, and each of the {name} is a table of its own.",
                kind_of(value.get_ref())
            );
            let fix = format!("Begin each with a line [{name}.NAME], with {called} for NAME.");
            self.fault(spot, name, Code::ValueWrong, detail, fix);
            return Vec::new();
        };
        let mut all = self.part(table, "", name.to_owned(), spot);
        let mut parts = Vec::new();
        for own in table.keys().map(|own| own.get_ref().as_ref()) {
            if let Some((spot, value)) = all.left.get(own).copied()
                && !value.get_ref().is_table()
            {
                let at = within(name, own);
                all.left.remove(own);
                let known: Vec<_> = shape::settings(section)
                    .iter()
                    .map(|one| one.name)
                    .collect();
                // `[apps]` with the settings of an app right in it.
                let fix = if known.contains(&own) {
                    format!(
                        "Say in the line above which one it is for: [{name}.NAME], with {called} for NAME."
                    )
                } else {
                    format!("Begin it with a line [{at}], and put its settings below.")
                };
                let detail = format!(
                    "This is {}, and each of the {name} is a table of its own.",
                    kind_of(value.get_ref())
                );
                self.fault(spot, &at, Code::ValueWrong, detail, fix);
            } else if let Some(part) = self.table(&mut all, own, section) {
                parts.push((own, part));
            }
        }
        parts
    }

    /// What is still here is nothing that a file can say.
    fn done(&mut self, part: Part<'_>) {
        let known: Vec<_> = shape::settings(part.section)
            .iter()
            .map(|one| one.name)
            .collect();
        for (name, (spot, _)) in part.left {
            if self.faults.len() == KEPT {
                self.count += 1;
                continue;
            }
            let meant = nearest(name, &known).map(|meant| {
                let table = shape::settings(part.section)
                    .iter()
                    .find(|one| one.name == meant);
                match table.map(|one| one.takes) {
                    Some(Takes::Named) => {
                        format!("You probably meant \"{meant}\", as in [{meant}.NAME]. ")
                    }
                    _ => format!("You probably meant \"{meant}\". "),
                }
            });
            let place = if part.at.is_empty() {
                "At the top of a file there can be".to_owned()
            } else {
                format!("In [{}] there can be", part.at)
            };
            let fix = format!(
                "{}{place}: {}.",
                meant.unwrap_or_default(),
                known.join(", ")
            );
            self.fault(
                spot,
                &within(&part.at, name),
                Code::SettingUnknown,
                "There is no such setting, so it would do nothing.",
                fix,
            );
        }
    }

    /// Reads a setting, if it is there.
    fn may<'a, T>(
        &mut self,
        part: &mut Part<'a>,
        name: &str,
        read: impl FnOnce(&mut Self, &str, Spot, Value<'a>) -> Option<T>,
    ) -> Option<T> {
        let (_, value) = part.left.remove(name)?;
        let spot = self.spot_of(value);
        read(self, &within(&part.at, name), spot, value)
    }

    fn text<'a>(&mut self, at: &str, spot: Spot, value: Value<'a>) -> Option<&'a str> {
        let Some(text) = value.get_ref().as_str() else {
            let detail = format!(
                "This is {}, and it has to be text.",
                kind_of(value.get_ref())
            );
            return self.wrong(spot, at, detail, "Give text, in quotes.");
        };
        if has_secret(text) {
            self.fault(
                spot,
                at,
                Code::SecretInFile,
                "A secret stands here, and a file is read by others and kept for long.",
                "Take it out, and keep it in a variable or a file of its own: { variable = \"NAME\" }. If anyone else has seen this file, make a new secret.",
            );
            return None;
        }
        Some(text)
    }

    /// Text that a rule is held against.
    fn held<T>(
        &mut self,
        at: &str,
        spot: Spot,
        value: Value<'_>,
        rule: impl FnOnce(&str) -> values::Read<T>,
    ) -> Option<T> {
        let text = self.text(at, spot, value)?;
        match rule(text) {
            Ok(value) => Some(value),
            Err(why) => self.wrong(spot, at, why.detail, why.fix),
        }
    }

    fn title(&mut self, part: &mut Part<'_>, name: &'static str) -> Option<String> {
        let kept = self.kept(part, name, values::title_kept);
        kept.map(|one| one.is)
    }

    /// For a rule that what is stored can be older than.
    fn kept(
        &mut self,
        part: &mut Part<'_>,
        name: &'static str,
        rule: impl FnOnce(&str) -> values::Read<values::Kept>,
    ) -> Option<At<String>> {
        let of = part.spot;
        self.may(part, name, |reader, at, spot, value| {
            let kept = reader.held(at, spot, value, rule)?;
            let is = reader.doubted((of, name), at, spot, kept);
            Some(At { spot, is })
        })
    }

    fn doubted(
        &mut self,
        of: (Spot, &'static str),
        at: &str,
        spot: Spot,
        (is, doubt): values::Kept,
    ) -> String {
        self.doubts.extend(doubt.map(|why| Doubt {
            of,
            is: is.clone(),
            fault: Fault {
                spot,
                at: at.to_owned(),
                code: Code::ValueWrong,
                detail: why.detail,
                fix: why.fix,
            },
        }));
        is
    }

    /// Where empty text stands for none.
    fn or_none(
        &mut self,
        part: &mut Part<'_>,
        name: &str,
        rule: fn(&str) -> values::Read<String>,
    ) -> Option<At<String>> {
        self.may(part, name, |reader, at, spot, value| {
            let is = reader.held(at, spot, value, or_empty(rule))?;
            Some(At { spot, is })
        })
    }

    fn flag(&mut self, part: &mut Part<'_>, name: &str) -> Option<At<bool>> {
        self.may(part, name, |reader, at, spot, value| {
            let Some(is) = value.get_ref().as_bool() else {
                let detail = format!(
                    "This is {}, and it has to be true or false.",
                    kind_of(value.get_ref())
                );
                return reader.wrong(spot, at, detail, "Give true or false, without quotes.");
            };
            Some(At { spot, is })
        })
    }

    /// A number within what the shape says of it.
    fn number(&mut self, part: &mut Part<'_>, name: &str) -> Option<u16> {
        let setting = shape::settings(part.section)
            .iter()
            .find(|setting| setting.name == name)?;
        let Takes::Number(from, to) = setting.takes else {
            return None;
        };
        self.may(part, name, |reader, at, spot, value| {
            let number = value.get_ref().as_integer();
            let number = number.filter(|number| number.radix() == 10);
            let number = number.and_then(|number| number.as_str().parse().ok());
            let Some(number) = number.filter(|number| (from..=to).contains(number)) else {
                return reader.wrong(
                    spot,
                    at,
                    format!("This has to be a whole number from {from} to {to}."),
                    "Give one of those, without quotes.",
                );
            };
            Some(number)
        })
    }

    /// Each of a list, with where it stands.
    fn each<'a, T>(
        &mut self,
        at: &str,
        spot: Spot,
        value: Value<'a>,
        read: impl Fn(&mut Self, &str, Spot, Value<'a>) -> Option<T>,
    ) -> Option<Vec<At<T>>> {
        let Some(items) = value.get_ref().as_array() else {
            let detail = format!(
                "This is {}, and it has to be a list.",
                kind_of(value.get_ref())
            );
            let fix = "Give a list, in square brackets, also when there is only one.";
            return self.wrong(spot, at, detail, fix);
        };
        let before = self.count;
        let mut all = Vec::with_capacity(items.len());
        for (number, item) in items.iter().enumerate() {
            if !self.effort.spend(1) {
                return None;
            }
            let spot = self.spot_of(item);
            let is = read(self, &format!("{at}[{number}]"), spot, item);
            all.extend(is.map(|is| At { spot, is }));
        }
        (self.count == before).then_some(all)
    }

    /// Says where something is in a list for the second time.
    fn not_twice<T>(&mut self, at: &str, list: &[At<T>], key: impl Fn(&T) -> String) -> Option<()> {
        let keys: Vec<_> = list.iter().map(|one| key(&one.is)).collect();
        let mut none = Some(());
        for number in twice(&keys) {
            let spot = list.get(number).map_or(Spot::default(), |one| one.spot);
            self.fault(
                spot,
                &format!("{at}[{number}]"),
                Code::NamedTwice,
                "This is in the list before.",
                "Leave it out here.",
            );
            none = None;
        }
        none
    }

    /// Up to `most` texts that a rule is held against, none of them twice.
    fn texts(
        &mut self,
        part: &mut Part<'_>,
        name: &str,
        (most, fewer): (usize, &str),
        rule: impl Fn(&str) -> values::Read<String>,
    ) -> Option<At<Vec<String>>> {
        self.may(part, name, |reader, at, spot, value| {
            let list = reader.each(at, spot, value, |reader, at, spot, value| {
                reader.held(at, spot, value, &rule)
            })?;
            if list.len() > most {
                let detail = format!(
                    "There are {} of these, and at most {most} are taken.",
                    list.len()
                );
                return reader.wrong(spot, at, detail, fewer);
            }
            reader.not_twice(at, &list, String::clone)?;
            let is = list.into_iter().map(|one| one.is).collect();
            Some(At { spot, is })
        })
    }

    fn who(&mut self, at: &str, spot: Spot, value: Value<'_>) -> Option<Who> {
        let text = self.text(at, spot, value)?;
        self.read_who(at, spot, text)
    }

    /// Someone by their address, or by their id.
    fn read_who(&mut self, at: &str, spot: Spot, text: &str) -> Option<Who> {
        if let Some(id) = values::uuid(text) {
            return Some(Who::Id(MembershipId::from_uuid(id)));
        }
        match mail_address(text) {
            Ok(address) => Some(Who::Address(address)),
            Err(NoAddress::Malformed) => self.wrong(
                spot,
                at,
                "This is not the email address of a person.",
                "Give an address, such as \"ada@example.com\". A person can be named by their id as well, from \"hallkeep person list\".",
            ),
            Err(why) => self.wrong(spot, at, why.to_string(), why.fix()),
        }
    }

    fn people(&mut self, part: &mut Part<'_>, name: &str) -> Option<Vec<At<Who>>> {
        self.may(part, name, |reader, at, spot, value| {
            let list = reader.each(at, spot, value, Self::who)?;
            reader.not_twice(at, &list, |who| match who {
                Who::Address(address) => address.to_ascii_lowercase(),
                Who::Id(id) => id.to_string(),
            })?;
            Some(list)
        })
    }

    /// The name of a table that is somebody's own, such as `wiki` in `[apps.wiki]`.
    fn own_name(&mut self, name: &str, part: &Part<'_>) -> bool {
        if let Err(why) = values::name(name) {
            self.wrong::<()>(part.spot, &part.at, why.detail, why.fix);
            return false;
        }
        true
    }

    fn renamed_from(&mut self, part: &mut Part<'_>, name: &str) -> Option<At<String>> {
        let before = self.may(part, "renamed_from", |reader, at, spot, value| {
            let is = reader.held(at, spot, value, values::name)?;
            Some(At { spot, is })
        })?;
        if before.is == name {
            return self.wrong(
                before.spot,
                &within(&part.at, "renamed_from"),
                "This is the name that it has here too.",
                "Leave this out, or give the name that it had before.",
            );
        }
        Some(before)
    }

    /// Nothing can become two things, or have the name before of something that is here as well.
    fn names_before<T>(
        &mut self,
        at: &str,
        all: &[T],
        names: impl Fn(&T) -> (&String, &Option<At<String>>),
    ) {
        let own: BTreeSet<_> = all.iter().map(|one| names(one).0).collect();
        let mut taken = BTreeSet::new();
        for one in all {
            let (name, Some(before)) = names(one) else {
                continue;
            };
            let detail = if own.contains(&before.is) {
                "This file has something else by this name, so it cannot be the name before as well."
            } else if !taken.insert(&before.is) {
                "Something else in this file has the same name before, and one cannot become two."
            } else {
                continue;
            };
            let at = format!("{}.renamed_from", within(at, name));
            self.wrong::<()>(
                before.spot,
                &at,
                detail,
                "Leave it out of one of the two. If both changes are meant, make the first in a plan of its own.",
            );
        }
    }

    fn organization(&mut self, mut part: Part<'_>) -> WantedOrganization {
        let name = self.may(&mut part, "name", |reader, at, spot, value| {
            let is = reader.held(at, spot, value, values::name)?;
            Some(At { spot, is })
        });
        let wanted = WantedOrganization {
            spot: part.spot,
            name,
            title: self.title(&mut part, "title"),
            audit_kept_days: self.number(&mut part, "audit_kept_days"),
            look: self.look(&mut part, "organization.look").map(Box::new),
        };
        self.done(part);
        wanted
    }

    fn look(&mut self, of: &mut Part<'_>, section: &'static str) -> Option<WantedLook> {
        let mut part = self.table(of, "look", section)?;
        let mut said = |name, rule| self.or_none(&mut part, name, rule).map(|one| one.is);
        let colour = said("colour", values::colour);
        let help_address = said("help_address", values::link_address);
        let terms_address = said("terms_address", values::link_address);
        let privacy_address = said("privacy_address", values::link_address);
        let line = self.kept(&mut part, "line", or_empty(values::look_line_kept));
        let line = line.map(|one| one.is);
        let spot = part.spot;
        self.done(part);
        Some(WantedLook {
            spot,
            colour,
            line,
            help_address,
            terms_address,
            privacy_address,
        })
    }

    fn sign_up(&mut self, app: &mut Part<'_>) -> Option<WantedSignUp> {
        let mut part = self.table(app, "sign_up", "apps.*.sign_up")?;
        let fewer = "Name fewer, or leave the list empty and let whoever signs up wait for a yes.";
        let most = (MOST_SIGN_UP_DOMAINS, fewer);
        let domains = self.texts(&mut part, "domains", most, values::domain);
        let wanted = WantedSignUp {
            open: self.flag(&mut part, "open"),
            domains: domains.map(|list| list.is.into_iter().collect()),
            waits: self.flag(&mut part, "waits"),
            own: self.flag(&mut part, "own"),
            keeps_apart: self.flag(&mut part, "keeps_apart"),
        };
        self.done(part);
        Some(wanted)
    }

    fn rules(&mut self, mut part: Part<'_>) -> WantedRules {
        let methods = self.may(&mut part, "methods", |reader, at, spot, value| {
            let list = reader.each(at, spot, value, |reader, at, spot, value| {
                let text = reader.text(at, spot, value)?;
                way(text).or_else(|| {
                    let meant = nearest(text, WAYS);
                    let meant = meant.map(|meant| format!("You probably meant \"{meant}\". "));
                    let fix = format!(
                        "{}These are there: {}.",
                        meant.unwrap_or_default(),
                        WAYS.join(", ")
                    );
                    reader.wrong(spot, at, "There is no such way to sign in.", fix)
                })
            })?;
            reader.not_twice(at, &list, |way| way.as_str().to_owned())?;
            if list.is_empty() {
                return reader.wrong(
                    spot,
                    at,
                    "No way to sign in is allowed, so nobody could.",
                    "Name at least one, such as \"passkey\".",
                );
            }
            Some(list.into_iter().map(|one| one.is).collect::<BTreeSet<_>>())
        });
        let change = RulesChange {
            methods,
            // Only an owner names them, signed in.
            owners_with_passkey: None,
            second_step: self.flag(&mut part, "second_step").map(|flag| flag.is),
            idle_minutes: self.number(&mut part, "idle_minutes"),
            longest_hours: self.number(&mut part, "longest_hours"),
        };
        let spot = part.spot;
        self.done(part);
        WantedRules { spot, change }
    }

    fn roles(&mut self, mut part: Part<'_>) -> Vec<WantedRole> {
        let mut roles = Vec::new();
        // The higher first, as they are in a plan.
        for role in [Role::Owner, Role::Admin, Role::Helper, Role::Auditor] {
            let spot = part.left.get(role.as_str()).map(|(spot, _)| *spot);
            let people = self.people(&mut part, role.as_str());
            if let Some((spot, people)) = spot.zip(people) {
                roles.push(WantedRole { spot, role, people });
            }
        }
        self.done(part);
        roles
    }

    fn group(&mut self, name: &str, mut part: Part<'_>) -> Option<WantedGroup> {
        let good = self.own_name(name, &part);
        let wanted = WantedGroup {
            spot: part.spot,
            name: name.to_owned(),
            renamed_from: self.renamed_from(&mut part, name),
            title: self.title(&mut part, "title"),
            external_id: self.kept(&mut part, "external_id", or_empty(values::outside_id_kept)),
            members: self.people(&mut part, "members"),
        };
        self.done(part);
        good.then_some(wanted)
    }

    fn app(&mut self, name: &str, mut part: Part<'_>) -> Option<WantedApp> {
        let good = self.own_name(name, &part);
        let of = self.template(&mut part);
        let by_template = matches!(
            &of,
            Some(At {
                is: OfTemplate::Saml(_),
                ..
            })
        );
        let saml = self.saml(name, &mut part, by_template);
        let front_check = self.table(&mut part, "front_check", "apps.*.front_check");
        let front_check = front_check.map(|part| self.front_check(name, part));
        let provisioning = self.table(&mut part, "provisioning", "apps.*.provisioning");
        let provisioning = provisioning.map(|part| Box::new(self.provisioning(part)));
        let public = self.flag(&mut part, "public");
        let is_public = public.as_ref().is_some_and(|public| public.is);
        let most = (MOST_ADDRESSES, FEWER_ADDRESSES);
        let rule = |sent: &str| values::address(sent, is_public);
        let may_be_sent = |sent: &str| values::redirect_address(sent, is_public);
        let redirect_addresses = self.texts(&mut part, "redirect_addresses", most, may_be_sent);
        let logout_addresses = self.texts(&mut part, "logout_addresses", most, rule);
        if let Some(list) = &redirect_addresses
            && list.is.is_empty()
            && front_check.is_none()
        {
            self.fault(
                list.spot,
                &within(&part.at, "redirect_addresses"),
                Code::ValueWrong,
                "There is no address, so nobody could be sent back to the app.",
                "Give at least one. The app's own documentation says which, often under \"redirect URI\" or \"callback URL\".",
            );
        }
        let pkce_required = self.flag(&mut part, "pkce_required");
        if let Some(pkce) = pkce_required.as_ref().filter(|pkce| is_public && !pkce.is) {
            self.fault(
                pkce.spot,
                &within(&part.at, "pkce_required"),
                Code::ValueWrong,
                "An app without a secret has nothing but PKCE to show that it is the one that asked.",
                "Leave this out, or make it true.",
            );
        }
        self.secret(&mut part, "secret", SecretKind::App, name);
        let secret = self.secrets.last();
        if let Some(secret) = secret.filter(|secret| secret.at == within(&part.at, "secret"))
            && is_public
        {
            let (spot, at) = (secret.spot, secret.at.clone());
            self.fault(
                spot,
                &at,
                Code::ValueWrong,
                "The app is public, so it has no secret.",
                "Leave this out. An app that can keep a secret has \"public\" set to false.",
            );
        }
        // What the template says is kept apart: it counts only when the app is made.
        let public_when_made = public.as_ref().map(|public| public.is);
        let of_template = of.map(|of| match of.is {
            OfTemplate::Oidc(is) => {
                let of = At { spot: of.spot, is };
                self.of_template(&of, public_when_made, &part.at)
            }
            OfTemplate::Saml(is) => of_saml_template(of.spot, &is),
        });
        let wanted = WantedApp {
            spot: part.spot,
            name: name.to_owned(),
            renamed_from: self.renamed_from(&mut part, name),
            title: self.title(&mut part, "title"),
            enabled: self.flag(&mut part, "enabled").map(|flag| flag.is),
            launch_address: self.address(&mut part, "launch_address"),
            public,
            redirect_addresses,
            logout_addresses: logout_addresses.map(|list| list.is),
            pkce_required,
            groups_in_id_token: self
                .flag(&mut part, "groups_in_id_token")
                .map(|flag| flag.is),
            profile_in_id_token: self
                .flag(&mut part, "profile_in_id_token")
                .map(|flag| flag.is),
            offline_access: self.flag(&mut part, "offline_access").map(|flag| flag.is),
            outlasts_sign_out: self
                .flag(&mut part, "outlasts_sign_out")
                .map(|flag| flag.is),
            tell_sign_out_address: self.address(&mut part, "tell_sign_out_address"),
            // A file that does not ask for names leaves alone what was switched on by hand.
            needs_full_name: self.flag(&mut part, "needs_full_name").map(|flag| flag.is),
            secret: None,
            unknown_secret: [0; 32],
            roles: self.app_roles(&mut part),
            access: self.access(&mut part),
            look: self.look(&mut part, "apps.*.look").map(Box::new),
            sign_up: self.sign_up(&mut part),
            front_check,
            saml,
            provisioning,
            of_template,
            template: None,
        };
        self.done(part);
        good.then_some(wanted)
    }

    /// What a template says of an app, held to the rules of what is written here. `public` is what
    /// the file says of it.
    fn of_template(
        &mut self,
        of: &At<Filled<'static>>,
        public: Option<bool>,
        at: &str,
    ) -> Box<WantedApp> {
        let add = &of.is.add;
        let public = public.unwrap_or(add.public);
        let redirect = &add.redirect_addresses;
        let redirect = self.all_held(of.spot, at, redirect, |sent| {
            values::redirect_address(sent, public)
        });
        let logout = add.logout_addresses.as_ref().and_then(|list| {
            self.all_held(of.spot, at, list, |sent| values::address(sent, public))
        });
        Box::new(WantedApp {
            spot: of.spot,
            template: Some(of.is.template.name.clone()),
            title: Some(of.is.template.title.clone()),
            launch_address: of.is.launch_address.clone(),
            public: Some(of.says(add.public)),
            redirect_addresses: redirect.map(|list| of.says(list)),
            logout_addresses: logout,
            pkce_required: Some(of.says(add.pkce_required)),
            groups_in_id_token: add.groups_in_id_token,
            profile_in_id_token: add.profile_in_id_token,
            offline_access: add.offline_access,
            tell_sign_out_address: add.tell_sign_out_address.clone(),
            needs_full_name: of.is.needs_full_name.then_some(true),
            ..WantedApp::default()
        })
    }

    /// The app that the template named here makes of what "blanks" says.
    fn template(&mut self, part: &mut Part<'_>) -> Option<At<OfTemplate>> {
        let named_here = part.left.contains_key("template");
        let named = self.may(part, "template", |reader, at, spot, value| {
            let text = reader.text(at, spot, value)?;
            match templates::find(text) {
                Some(is) => Some(At { spot, is }),
                None => reader.wrong(
                    spot,
                    at,
                    "There is no template of this name.",
                    templates::meant_by(text, "\"hallkeep app templates\" lists them."),
                ),
            }
        });
        let before = self.count;
        let blanks = self.may(part, "blanks", |reader, at, spot, value| {
            let Some(table) = value.get_ref().as_table() else {
                let detail = format!(
                    "This is {}, and it has to be a table.",
                    kind_of(value.get_ref())
                );
                let fix =
                    "Give each blank with its text: { app_url = \"https://grafana.example.com\" }.";
                return reader.wrong(spot, at, detail, fix);
            };
            let part = reader.part(table, "", at.to_owned(), spot);
            let mut blanks = BTreeMap::new();
            let mut spots = HashMap::new();
            for (name, (_, value)) in part.left {
                let spot = reader.spot_of(value);
                if let Some(text) = reader.text(&within(at, name), spot, value) {
                    blanks.insert(name.to_owned(), text.to_owned());
                    spots.insert(name.to_owned(), spot);
                }
            }
            Some((At { spot, is: blanks }, spots))
        });
        let Some(named) = named else {
            if let Some((blanks, _)) = blanks.filter(|_| !named_here) {
                self.fault(
                    blanks.spot,
                    &within(&part.at, "blanks"),
                    Code::ValueWrong,
                    "This says what to fill a template's blanks with, and no template is named.",
                    "Name one as \"template\", or leave this out.",
                );
            }
            return None;
        };
        // What is wrong with the blanks themselves is told of already.
        if self.count > before {
            return None;
        }
        let (blanks, spots) = blanks.map_or_else(
            || (BTreeMap::new(), HashMap::new()),
            |(blanks, spots)| (blanks.is, spots),
        );
        let is_by_saml = named.is.is_by_saml();
        if !is_by_saml && part.left.contains_key("saml") {
            return self.wrong(
                named.spot,
                &within(&part.at, "template"),
                "The app uses SAML, and this is for one that uses OpenID Connect.",
                format!(
                    "Leave it out, or take [{}.saml] out if the app does not use SAML.",
                    part.at
                ),
            );
        }
        let made = match is_by_saml {
            // Whether the connection is one that is taken only the server can say, which asks it of this
            // as of one that is written in the file.
            true => named.is.saml_app(&blanks, |_| Ok(())).map(OfTemplate::Saml),
            false => named.is.app(&blanks).map(OfTemplate::Oidc),
        };
        match made {
            Ok(is) => Some(At {
                spot: named.spot,
                is,
            }),
            Err(NotMade::Cannot(why)) => {
                let detail = format!("Hallkeep cannot connect {} yet. {why}", named.is.title);
                let at = within(&part.at, "template");
                self.wrong(named.spot, &at, detail, templates::NOT_BY_IT)
            }
            Err(NotMade::Blanks(faults)) => {
                let at = within(&part.at, "blanks");
                for fault in faults {
                    let spot = spots.get(&fault.blank).copied().unwrap_or(named.spot);
                    let at = within(&at, &fault.blank);
                    self.fault(spot, &at, Code::ValueWrong, fault.detail, fault.fix);
                }
                None
            }
        }
    }

    /// The addresses that a template makes, by the rule for one that is written here.
    fn all_held(
        &mut self,
        spot: Spot,
        at: &str,
        list: &[String],
        rule: impl Fn(&str) -> values::Read<String>,
    ) -> Option<Vec<String>> {
        let good = list.iter().filter_map(|one| match rule(one) {
            Ok(one) => Some(one),
            Err(why) => self.wrong(spot, &within(at, "blanks"), why.detail, why.fix),
        });
        let good: Vec<_> = good.collect();
        (good.len() == list.len()).then_some(good)
    }

    fn address(&mut self, part: &mut Part<'_>, name: &str) -> Option<String> {
        let address = self.or_none(part, name, values::web_address);
        address.map(|address| address.is)
    }

    fn opened_app(&mut self, name: &str, mut part: Part<'_>) -> Option<WantedOpenedApp> {
        let app = values::uuid(name).map(AppId::from_uuid);
        if app.is_none() {
            self.fault(
                part.spot,
                &part.at,
                Code::ValueWrong,
                "An app of another organization is named by its id: two of them can have one short name.",
                "Give its id, from \"hallkeep app from-others\", as in [opened_apps.0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e].",
            );
        }
        let access = self.access(&mut part);
        let spot = part.spot;
        self.done(part);
        app.map(|app| WantedOpenedApp { spot, app, access })
    }

    fn front_check(&mut self, app: &str, mut part: Part<'_>) -> WantedFrontCheck {
        let issuer = self.issuer;
        let host = self.may(&mut part, "host", |reader, at, spot, value| {
            let is = reader.held(at, spot, value, |sent| values::host(sent, issuer))?;
            Some(At { spot, is })
        });
        let most = (MOST_NETWORKS, FEWER_NETWORKS);
        let networks = self.texts(&mut part, "proxy_networks", most, values::network);
        let refuse = self.flag(&mut part, "refuse_sent_headers");
        self.secret(&mut part, "proxy_key", SecretKind::ProxyKey, app);
        let spot = part.spot;
        self.done(part);
        WantedFrontCheck {
            spot,
            host,
            proxy_networks: networks.map(|networks| networks.is),
            refuse_sent_headers: refuse.map(|flag| flag.is),
            proxy_key: None,
            unknown_key: [0; 32],
        }
    }

    fn provisioning(&mut self, mut part: Part<'_>) -> WantedProvisioning {
        if let Some((spot, _)) = part.left.remove("token") {
            self.fault(
                spot,
                &within(&part.at, "token"),
                Code::SecretInFile,
                "The token of an app goes into no file: a file is read by others and kept for long.",
                "Take it out, and give it to Hallkeep where you connect the app. If anyone else has seen this file, make a new token at the app.",
            );
        }
        let address = self.may(&mut part, "address", |reader, at, spot, value| {
            let is = reader.text(at, spot, value)?.trim().to_owned();
            Some(At { spot, is })
        });
        let flag = |reader: &mut Self, part: &mut Part<'_>, name: &str| {
            reader.flag(part, name).map(|flag| flag.is)
        };
        let wanted = WantedProvisioning {
            spot: part.spot,
            address,
            closing: self.word(&mut part, "closing", Closing::ALL, Closing::as_str),
            puts_right: flag(self, &mut part, "puts_right"),
            external_ids: self.word(
                &mut part,
                "external_ids",
                ExternalIds::ALL,
                ExternalIds::as_str,
            ),
            keeps_user_name: flag(self, &mut part, "keeps_user_name"),
            finds_by_external_id: flag(self, &mut part, "finds_by_external_id"),
            finds_by_address: self.word(
                &mut part,
                "finds_by_address",
                FindsByAddress::ALL,
                FindsByAddress::as_str,
            ),
            changes: self.word(&mut part, "changes", Changes::ALL, Changes::as_str),
            closed_holds_address: flag(self, &mut part, "closed_holds_address"),
            groups: flag(self, &mut part, "groups"),
            plain_json: flag(self, &mut part, "plain_json"),
        };
        self.done(part);
        wanted
    }

    /// Where a secret is kept. Only that is read, here and on the server.
    fn secret(&mut self, part: &mut Part<'_>, name: &str, kind: SecretKind, app: &str) {
        const WHERE: &str = "Say where it is kept: { variable = \"NAME\" } for a variable, or { file = \"PATH\" } for a file, of the machine that runs \"hallkeep plan\".";
        let from = self.may(part, name, |reader, at, spot, value| {
            let Some(table) = value.get_ref().as_table() else {
                let secret = value.get_ref().is_str();
                let code = if secret { Code::SecretInFile } else { Code::ValueWrong };
                let detail = if secret {
                    "This is to be where the secret is kept, and never the secret itself."
                } else {
                    "This does not say where the secret is kept."
                };
                let shared = if secret {
                    " If this was the secret and anyone else has seen the file, make a new one."
                } else {
                    ""
                };
                reader.fault(spot, at, code, detail, format!("{WHERE}{shared}"));
                return None;
            };
            let mut part = reader.part(table, "", at.to_owned(), spot);
            let before = reader.count;
            let variable = reader.may(&mut part, "variable", |reader, at, spot, value| {
                let text = reader.text(at, spot, value)?;
                if is_variable(text) {
                    return Some(Kept::Variable(text.to_owned()));
                }
                reader.wrong(
                    spot,
                    at,
                    "This is not the name of a variable.",
                    "Give the name alone, such as \"WIKI_SECRET\", without a $.",
                )
            });
            let file = reader.may(&mut part, "file", |reader, at, spot, value| {
                let text = reader.text(at, spot, value)?;
                if !text.is_empty() && !text.chars().any(char::is_control) {
                    return Some(Kept::File(text.to_owned()));
                }
                reader.wrong(
                    spot,
                    at,
                    "This is not the path of a file.",
                    "Give one, such as \"wiki.secret\". It begins at the folder that this file is in.",
                )
            });
            if reader.count > before {
                return None;
            }
            let others = part.left.keys().next().is_some();
            match (variable, file) {
                (Some(from), None) | (None, Some(from)) if !others => Some(At { spot, is: from }),
                _ => reader.wrong(spot, at, "This does not say one place where the secret is kept.", WHERE),
            }
        });
        if let Some(from) = from {
            self.secrets.push(SecretRef {
                at: within(&part.at, name),
                spot: from.spot,
                from: from.is,
                kind,
                app: app.to_owned(),
            });
        }
    }

    /// The app's own roles: a title for each, or a table with more.
    fn app_roles(&mut self, part: &mut Part<'_>) -> Option<Vec<WantedAppRole>> {
        self.may(part, "roles", |reader, at, spot, value| {
            let Some(table) = value.get_ref().as_table() else {
                let detail = format!("This is {}, and it has to be a table.", kind_of(value.get_ref()));
                let fix = "Give each role with what people call it: { admin = \"Admin\", editor = \"Editor\" }.";
                return reader.wrong(spot, at, detail, fix);
            };
            let part = reader.part(table, "", at.to_owned(), spot);
            let mut roles = Vec::new();
            for (name, (spot, value)) in part.left {
                let at = within(at, name);
                if let Err(why) = values::name(name) {
                    reader.wrong::<()>(spot, &at, why.detail, why.fix);
                    continue;
                }
                roles.extend(reader.app_role(name, &at, spot, value));
            }
            reader.names_before(at, &roles, |one| (&one.name, &one.renamed_from));
            Some(roles)
        })
    }

    fn app_role(
        &mut self,
        name: &str,
        at: &str,
        spot: Spot,
        value: Value<'_>,
    ) -> Option<WantedAppRole> {
        let Some(table) = value.get_ref().as_table() else {
            let of_title = self.spot_of(value);
            let title = self.held(at, of_title, value, values::title_kept)?;
            let title = self.doubted((spot, "title"), at, of_title, title);
            return Some(WantedAppRole {
                spot,
                name: name.to_owned(),
                renamed_from: None,
                title,
            });
        };
        let mut part = self.part(table, "", at.to_owned(), spot);
        let title = self.title(&mut part, "title");
        let renamed_from = self.renamed_from(&mut part, name);
        if let Some((other, (spot, _))) = part.left.into_iter().next() {
            self.fault(
                spot,
                &within(at, other),
                Code::SettingUnknown,
                "There is no such setting, so it would do nothing.",
                "A role has a title, and renamed_from.",
            );
        }
        Some(WantedAppRole {
            spot,
            name: name.to_owned(),
            renamed_from,
            title: title.unwrap_or_else(|| name.to_owned()),
        })
    }

    fn access(&mut self, part: &mut Part<'_>) -> Option<Vec<WantedAccess>> {
        self.may(part, "access", |reader, at, spot, value| {
            let list = reader.each(at, spot, value, Self::one_access)?;
            reader.not_twice(at, &list, |access| {
                let to = match &access.to {
                    Holder::Person(Who::Address(address)) => address.to_ascii_lowercase(),
                    Holder::Person(Who::Id(id)) => id.to_string(),
                    Holder::Group(name) => name.clone(),
                };
                format!("{to} {}", access.role.as_deref().unwrap_or_default())
            })?;
            Some(list.into_iter().map(|one| one.is).collect())
        })
    }

    fn one_access(&mut self, at: &str, spot: Spot, value: Value<'_>) -> Option<WantedAccess> {
        const SUCH_AS: &str = "Give the short name of a group, the email address of a person, or { to = \"staff\", role = \"admin\" }.";
        let Some(table) = value.get_ref().as_table() else {
            if !value.get_ref().is_str() {
                let detail = format!("This is {}, and says nobody.", kind_of(value.get_ref()));
                return self.wrong(spot, at, detail, SUCH_AS);
            }
            let text = self.text(at, spot, value)?;
            let to = self.holder(at, spot, text)?;
            return Some(WantedAccess {
                spot,
                to,
                role: None,
            });
        };
        let mut part = self.part(table, "", at.to_owned(), spot);
        let has_to = part.left.contains_key("to");
        let to = self.may(&mut part, "to", |reader, at, spot, value| {
            let text = reader.text(at, spot, value)?;
            reader.holder(at, spot, text)
        });
        let role = self.may(&mut part, "role", |reader, at, spot, value| {
            reader.held(at, spot, value, values::name)
        });
        if !has_to {
            self.fault(
                spot,
                &within(at, "to"),
                Code::SettingMissing,
                "This does not say who has access.",
                SUCH_AS,
            );
        }
        if let Some((other, (spot, _))) = part.left.into_iter().next() {
            self.fault(
                spot,
                &within(at, other),
                Code::SettingUnknown,
                "There is no such setting, so it would do nothing.",
                "Access has \"to\" and \"role\".",
            );
        }
        Some(WantedAccess {
            spot,
            to: to?,
            role,
        })
    }

    /// A person, or else a group.
    fn holder(&mut self, at: &str, spot: Spot, text: &str) -> Option<Holder<Who, String>> {
        if text.contains('@') || values::uuid(text).is_some() {
            return self.read_who(at, spot, text).map(Holder::Person);
        }
        if values::is_name(text) {
            return Some(Holder::Group(text.to_owned()));
        }
        let fix = if values::means_everyone(text) {
            values::NO_EVERYONE
        } else {
            "Give one of the two, such as \"staff\" or \"ada@example.com\". A title is not a name."
        };
        self.wrong(
            spot,
            at,
            "This is neither the short name of a group nor the email address of a person.",
            fix,
        )
    }
}

fn way(text: &str) -> Option<Method> {
    let ways = [
        Method::Passkey,
        Method::Password,
        Method::EmailCode,
        Method::OutsideLogin,
        Method::OutsideLoginOfApp,
    ];
    ways.into_iter().find(|way| way.as_str() == text)
}

fn is_variable(text: &str) -> bool {
    let first = text.chars().next();
    first.is_some_and(|letter| letter.is_ascii_alphabetic() || letter == '_')
        && text
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}
