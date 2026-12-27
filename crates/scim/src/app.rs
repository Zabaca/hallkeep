//! An app as it is set up, and what is asked of it.

use std::collections::HashSet;

use aws_lc_rs::digest::{Context, SHA256};
use serde::Serialize;
use time::OffsetDateTime;
use url::{Host, Url};

use crate::reading::{self, Asked, Read};
use crate::ways::{ExternalIds, FindsByAddress};
use crate::{
    AccountId, Answer, AppAccount, Closing, Fault, LONGEST_ANSWER, Method, NotSent, Person,
    Preview, Print, Request, Sends, Should, Step, Token, Ways, matching,
};

/// Accounts that are asked for at once. Many apps send fewer, which changes nothing.
const PAGE: usize = 100;
/// Accounts that are read of one app.
pub const MOST_ACCOUNTS: usize = 20_000;
/// Letters that are kept of one list, which is a few megabytes. Real accounts take a few hundred.
const MOST_KEPT: usize = 16 * 1024 * 1024;
/// Requests for one list, for an app that sends few accounts at a time.
const MOST_PAGES: usize = 2_000;

/// An app that takes SCIM 2.0. `Debug` does not show the token.
#[derive(Clone, Debug)]
pub struct App {
    address: Url,
    token: Token,
    ways: Ways,
    closing: Closing,
}

/// An app's list of accounts, as far as it has been read. It goes on where it stopped when something came
/// between, such as an app that asks to wait.
#[derive(Clone, Debug)]
pub struct Listing {
    filter: Option<String>,
    accounts: Vec<AppAccount>,
    ids: HashSet<AccountId>,
    letters: usize,
    /// How many the app has sent, read or not.
    sent: usize,
    pages: usize,
    unread: usize,
    is_whole: bool,
}

impl Listing {
    pub fn new() -> Self {
        Self::of(None)
    }

    /// Of those alone that the filter finds. An app may send others all the same.
    fn of(filter: Option<String>) -> Self {
        Self {
            filter,
            accounts: Vec::new(),
            ids: HashSet::new(),
            letters: 0,
            sent: 0,
            pages: 0,
            unread: 0,
            is_whole: false,
        }
    }

    pub fn is_whole(&self) -> bool {
        self.is_whole
    }

    fn add(&mut self, page: reading::Page) -> Result<(), Fault> {
        self.pages += 1;
        self.sent = self.sent.saturating_add(page.length);
        let before = self.accounts.len();
        self.unread += page.length.saturating_sub(page.accounts.len());
        for account in page.accounts {
            if !self.ids.insert(account.id.clone()) {
                continue;
            }
            self.letters = self.letters.saturating_add(letters(&account));
            self.accounts.push(account);
        }
        if page.length == 0 || self.sent >= page.total {
            self.unread = self
                .unread
                .saturating_add(page.total.saturating_sub(self.sent));
            self.is_whole = true;
        }
        let too_many = self.accounts.len() > MOST_ACCOUNTS || self.letters > MOST_KEPT;
        // An app that knows no pages sends the same one again and again.
        let has_none_new = !self.is_whole && self.accounts.len() == before;
        if too_many || has_none_new || !self.is_whole && self.pages >= MOST_PAGES {
            self.is_whole = false;
            return Err(Fault::Endless);
        }
        Ok(())
    }
}

impl Default for Listing {
    fn default() -> Self {
        Self::new()
    }
}

fn letters(account: &AppAccount) -> usize {
    let texts = [&account.external_id, &account.name];
    let names = [&account.given_name, &account.family_name];
    let some = texts.into_iter().chain(names).flatten();
    let all = some.chain(&account.addresses).chain([&account.user_name]);
    all.map(String::len).sum::<usize>() + account.id.as_str().len()
}

impl App {
    /// The address is the one below which the app has its `Users`. It begins with `https://`, since the
    /// token goes there, but on this machine itself.
    pub fn new(address: &str, token: Token, ways: Ways, closing: Closing) -> Result<Self, Fault> {
        let address = Url::parse(address.trim()).map_err(|_| Fault::UnfitAddress)?;
        let is_here = match address.host() {
            Some(Host::Domain(name)) => name == "localhost",
            Some(Host::Ipv4(four)) => four.is_loopback(),
            Some(Host::Ipv6(six)) => six.is_loopback(),
            None => false,
        };
        let is_safe = address.scheme() == "https" || address.scheme() == "http" && is_here;
        let has_more = address.query().is_some() || address.fragment().is_some();
        let has_name = !address.username().is_empty() || address.password().is_some();
        if !is_safe || has_more || has_name {
            return Err(Fault::UnfitAddress);
        }
        Ok(Self {
            address,
            token,
            ways,
            closing,
        })
    }

    pub fn ways(&self) -> &Ways {
        &self.ways
    }

    pub fn closing(&self) -> Closing {
        self.closing
    }

    /// Whether there is an app at the address that lets the token in. It asks for one account and keeps
    /// nothing.
    pub async fn check(&self, sends: &impl Sends, now: OffsetDateTime) -> Result<(), Fault> {
        let address = self.list_address(None, 1, 1)?;
        let answer = self
            .ask(sends, Method::Get, address, None, Asked::List, now)
            .await?;
        reading::page(&answer.body, &self.token)?;
        Ok(())
    }

    /// Reads the list until it is whole. After a fault it can be called again with the same listing, and
    /// goes on with the page that did not come.
    pub async fn read_on(
        &self,
        sends: &impl Sends,
        listing: &mut Listing,
        now: OffsetDateTime,
    ) -> Result<(), Fault> {
        while !listing.is_whole {
            let address = self.list_address(listing.filter.as_deref(), listing.sent + 1, PAGE)?;
            let answer = self
                .ask(sends, Method::Get, address, None, Asked::List, now)
                .await?;
            listing.add(reading::page(&answer.body, &self.token)?)?;
        }
        Ok(())
    }

    /// What would be done for these people, each of whom is there once. None before the list is whole:
    /// who is missing from it would look as if they had no account.
    pub fn preview(&self, people: &[Person], listing: &Listing) -> Option<Preview> {
        if !listing.is_whole || listing.filter.is_some() {
            return None;
        }
        let (steps, not_known) = matching::steps(people, &listing.accounts, &self.ways);
        Some(Preview {
            steps,
            not_known,
            unread: listing.unread,
            print: self.print(people, listing)?,
        })
    }

    /// The order in which people and accounts came is not part of it.
    fn print(&self, people: &[Person], listing: &Listing) -> Option<Print> {
        #[derive(Serialize)]
        struct WorkedOutFrom<'a> {
            address: &'a str,
            ways: &'a Ways,
            closing: Closing,
            people: Vec<&'a Person>,
            accounts: Vec<&'a AppAccount>,
            unread: usize,
        }
        let mut people: Vec<_> = people.iter().collect();
        people.sort_by_key(|person| person.id);
        let mut accounts: Vec<_> = listing.accounts.iter().collect();
        accounts.sort_by(|one, other| one.id.cmp(&other.id));
        let from = WorkedOutFrom {
            address: self.address.as_str(),
            ways: &self.ways,
            closing: self.closing,
            people,
            accounts,
            unread: listing.unread,
        };
        let mut hash = Context::new(&SHA256);
        hash.update(&serde_json::to_vec(&from).ok()?);
        hash.finish().as_ref().try_into().ok().map(Print)
    }

    /// What is to be done for one person now. Their account is looked up by the app's id, then by ours, and
    /// by their address for somebody who should have one. Others here are not known, so whether the account
    /// is just as much theirs is not told.
    pub async fn look_up(
        &self,
        sends: &impl Sends,
        person: &Person,
        now: OffsetDateTime,
    ) -> Result<Step, Fault> {
        let mut found = Vec::new();
        if let Some(id) = &person.account {
            let there = self.read_one(sends, id, now).await?;
            found.extend(there.map(|read| read.account));
        }
        let own = match &person.should {
            Should::Have(profile) => matching::compared(&profile.address),
            Should::HaveNone => None,
        };
        let has_own = |one: &AppAccount| {
            own.as_ref()
                .is_some_and(|own| matching::addresses(one).contains(own))
        };
        let id = person.id.as_uuid().to_string();
        let is_ours = |one: &AppAccount| {
            let keeps_ours = self.ways.external_ids != ExternalIds::NotKept;
            keeps_ours && one.external_id.as_deref() == Some(id.as_str())
        };
        // Which questions are still to be asked. One about the whole list answers all of them.
        let mut questions = Vec::new();
        if found.is_empty() && self.ways.external_ids != ExternalIds::NotKept {
            let filter = format!("externalId eq \"{id}\"");
            questions.push(self.ways.finds_by_external_id.then_some(filter));
        }
        // Somebody whose account has the address holds it already.
        if let Should::Have(profile) = &person.should
            && own.is_some()
            && !found.iter().any(has_own)
        {
            questions.extend(self.by_address(&profile.address));
        }
        if questions.contains(&None) {
            questions = vec![None];
        }
        for filter in questions {
            let all = self.search(sends, filter, now).await?;
            // Some apps know no such filter and send everybody.
            found.extend(all.into_iter().filter(|one| is_ours(one) || has_own(one)));
        }
        let mut ids = HashSet::new();
        found.retain(|account| ids.insert(account.id.clone()));
        let (steps, _) = matching::steps(std::slice::from_ref(person), &found, &self.ways);
        let step = steps.into_iter().next().map(|(_, step)| step);
        Ok(step.unwrap_or(Step::Nothing))
    }

    /// The questions that find an address: one filter in each, since some apps take no more, or the whole
    /// list.
    fn by_address(&self, address: &str) -> Vec<Option<String>> {
        let attribute = match self.ways.finds_by_address {
            FindsByAddress::Standard => "emails.value",
            FindsByAddress::Email => "email",
            FindsByAddress::Never => return vec![None],
        };
        // As a text of JSON (RFC 7644, 3.4.2.2), so nothing in it ends the filter.
        let address = serde_json::Value::from(address);
        let mut filters = vec![Some(format!("{attribute} eq {address}"))];
        if self.ways.keeps_user_name {
            filters.push(Some(format!("userName eq {address}")));
        }
        filters
    }

    async fn search(
        &self,
        sends: &impl Sends,
        filter: Option<String>,
        now: OffsetDateTime,
    ) -> Result<Vec<AppAccount>, Fault> {
        let mut listing = Listing::of(filter);
        self.read_on(sends, &mut listing, now).await?;
        Ok(listing.accounts)
    }

    /// One account by the app's id. None when it is not there.
    pub(crate) async fn read_one(
        &self,
        sends: &impl Sends,
        id: &AccountId,
        now: OffsetDateTime,
    ) -> Result<Option<Read>, Fault> {
        let address = self.account_address(id)?;
        let answer = self.send(sends, Method::Get, address, None).await?;
        if matches!(answer.status, 404 | 410) {
            return Ok(None);
        }
        if let Some(fault) = reading::fault(&answer, Asked::One, now) {
            return Err(fault);
        }
        let read = reading::one(&answer.body, &self.token)?;
        // It is somebody else's then, whatever it says.
        if read.account.id != *id {
            return Err(Fault::NotScim);
        }
        Ok(Some(read))
    }

    pub(crate) fn token(&self) -> &Token {
        &self.token
    }

    /// Asks, and gives back an answer that says yes.
    pub(crate) async fn ask(
        &self,
        sends: &impl Sends,
        method: Method,
        address: Url,
        body: Option<String>,
        asked: Asked,
        now: OffsetDateTime,
    ) -> Result<Answer, Fault> {
        let answer = self.send(sends, method, address, body).await?;
        match reading::fault(&answer, asked, now) {
            Some(fault) => Err(fault),
            None => Ok(answer),
        }
    }

    pub(crate) async fn send(
        &self,
        sends: &impl Sends,
        method: Method,
        address: Url,
        body: Option<String>,
    ) -> Result<Answer, Fault> {
        let request = Request {
            method,
            address,
            token: self.token.clone(),
            media_type: if self.ways.plain_json {
                "application/json"
            } else {
                "application/scim+json"
            },
            body,
        };
        let answer = sends.send(request).await.map_err(|why| match why {
            NotSent::Address => Fault::UnfitAddress,
            NotSent::NoAnswer => Fault::NoAnswer,
            NotSent::TooMuch => Fault::TooMuch,
        })?;
        if answer.body.len() > LONGEST_ANSWER {
            return Err(Fault::TooMuch);
        }
        Ok(answer)
    }

    pub(crate) fn users_address(&self) -> Result<Url, Fault> {
        self.below(&["Users"])
    }

    pub(crate) fn account_address(&self, id: &AccountId) -> Result<Url, Fault> {
        self.below(&["Users", id.as_str()])
    }

    /// Each part is one part, whatever is in it.
    fn below(&self, parts: &[&str]) -> Result<Url, Fault> {
        let mut address = self.address.clone();
        let mut path = address
            .path_segments_mut()
            .map_err(|()| Fault::UnfitAddress)?;
        path.pop_if_empty().extend(parts);
        drop(path);
        Ok(address)
    }

    fn list_address(&self, filter: Option<&str>, start: usize, count: usize) -> Result<Url, Fault> {
        let mut address = self.users_address()?;
        let mut query = address.query_pairs_mut();
        if let Some(filter) = filter {
            query.append_pair("filter", filter);
        }
        query.append_pair("startIndex", &start.to_string());
        query.append_pair("count", &count.to_string());
        drop(query);
        // A space as a form writes it is a plus to some apps. A plus that was sent is `%2B` by now.
        let query = address.query().unwrap_or_default().replace('+', "%20");
        address.set_query(Some(&query));
        Ok(address)
    }
}
