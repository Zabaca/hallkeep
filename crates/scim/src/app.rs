//! An app as it is set up, and what is asked of it.

use std::collections::HashSet;
use std::fmt;

use aws_lc_rs::digest::{Context, SHA256};
use hallkeep_core::MembershipId;
use serde::Serialize;
use time::OffsetDateTime;
use url::{Host, Url};

use crate::matching::Whose;
use crate::reading::{self, Asked, Read};
use crate::ways::{ExternalIds, FindsByAddress};
use crate::{
    AccountId, Answer, AppAccount, By, Closing, Fault, LONGEST_ANSWER, Method, NotSent, Person,
    Preview, Print, Request, Sends, Should, Step, Token, Unclear, Ways, matching,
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
/// between, such as an app that asks to wait. `Debug` shows how far it has come.
#[derive(Clone)]
pub struct Listing {
    filter: Option<String>,
    accounts: Vec<AppAccount>,
    ids: HashSet<AccountId>,
    letters: usize,
    /// How many the app has sent, read or not, and also twice.
    sent: usize,
    /// How many there are, as the app says. The most that it said, since it can say less on its last page.
    total: usize,
    /// How many of those sent have no id that can be one.
    unfit: usize,
    pages: usize,
    is_over: bool,
    /// Known to be somebody's, not in the list, and there when they were asked for by themselves.
    left_out: Vec<AccountId>,
    /// The same, and not there either.
    gone: HashSet<AccountId>,
}

impl fmt::Debug for Listing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (read, total) = (self.accounts.len(), self.total);
        write!(f, "Listing({read} of {total}, over: {})", self.is_over)
    }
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
            total: 0,
            unfit: 0,
            pages: 0,
            is_over: false,
            left_out: Vec::new(),
            gone: HashSet::new(),
        }
    }

    /// Whether the list came to its end, with as many different accounts as the app says there are.
    pub fn is_whole(&self) -> bool {
        self.is_over && self.unread() == 0
    }

    /// Whether as many were read as the app says there are, from one page at least.
    fn has_all(&self) -> bool {
        self.pages > 0 && self.unread() == 0
    }

    /// How many are missing, for all that is known.
    fn unread(&self) -> usize {
        self.unfit.max(self.total.saturating_sub(self.ids.len()))
    }

    /// The list is over with a page that brings nobody new, whatever the app says of how many there are: some
    /// count only the page.
    fn add(&mut self, page: reading::Page) -> Result<(), Fault> {
        self.pages += 1;
        self.sent = self.sent.saturating_add(page.length);
        self.total = self.total.max(page.total);
        self.unfit += page.length.saturating_sub(page.accounts.len());
        let before = self.accounts.len();
        for account in page.accounts {
            self.keep(account);
        }
        let too_many = self.accounts.len() > MOST_ACCOUNTS || self.letters > MOST_KEPT;
        let is_over = self.accounts.len() == before;
        // An app that knows no pages sends the same one again and again.
        let is_stuck = is_over && page.length > 0 && self.ids.len() < self.total;
        if too_many || is_stuck || !is_over && self.pages >= MOST_PAGES {
            return Err(Fault::Endless);
        }
        self.is_over = is_over;
        Ok(())
    }

    fn keep(&mut self, account: AppAccount) {
        if self.ids.insert(account.id.clone()) {
            self.letters = self.letters.saturating_add(letters(&account));
            self.accounts.push(account);
        }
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

    /// Reads the list to its end. After a fault it can be called again with the same listing, and
    /// goes on with the page that did not come.
    pub async fn read_on(
        &self,
        sends: &impl Sends,
        listing: &mut Listing,
        now: OffsetDateTime,
    ) -> Result<(), Fault> {
        while !listing.is_over {
            let address = self.list_address(listing.filter.as_deref(), listing.sent + 1, PAGE)?;
            let answer = self.send(sends, Method::Get, address, None).await?;
            // Some apps know no page after the last one.
            if matches!(answer.status, 400 | 404) && listing.has_all() {
                listing.is_over = true;
                break;
            }
            if let Some(fault) = reading::fault(&answer, Asked::List, now) {
                return Err(fault);
            }
            listing.add(reading::page(&answer.body, &self.token)?)?;
        }
        Ok(())
    }

    /// Asks for the accounts that are known to be these people's and that the list leaves out, each by
    /// itself. After a fault it goes on with the one that did not come.
    pub async fn ask_for(
        &self,
        sends: &impl Sends,
        people: &[Person],
        listing: &mut Listing,
        now: OffsetDateTime,
    ) -> Result<(), Fault> {
        for id in people.iter().filter_map(|person| person.account.as_ref()) {
            if listing.ids.contains(id) || listing.gone.contains(id) {
                continue;
            }
            match self.read_one(sends, id, now).await? {
                Some(read) => {
                    listing.left_out.push(id.clone());
                    listing.keep(read.account);
                }
                None => _ = listing.gone.insert(id.clone()),
            }
        }
        Ok(())
    }

    /// What would be done for these people, each of whom is there once. None before the list came to its
    /// end: who is missing from it would look as if they had no account.
    pub fn preview(&self, people: &[Person], listing: &Listing) -> Option<Preview> {
        if !listing.is_over || listing.filter.is_some() {
            return None;
        }
        let (mut steps, not_known) =
            matching::steps(people, &listing.accounts, &self.ways, self.closing);
        for (person, (_, step)) in people.iter().zip(&mut steps) {
            let is_missing = person
                .account
                .as_ref()
                .is_some_and(|id| !listing.ids.contains(id) && !listing.gone.contains(id));
            // Whoever is to get one is looked up once more before it is made.
            let is_doubtful = match step {
                Step::Nothing => is_missing || listing.unread() > 0,
                Step::Make(_) => is_missing,
                _ => false,
            };
            if is_doubtful {
                *step = Step::Unclear(Unclear::LeftOut);
            }
        }
        let mut preview = Preview {
            steps,
            not_known,
            unread: listing.unread(),
            left_out: listing.left_out.clone(),
            print: Print([0; 32]),
        };
        preview.print = self.print(&preview)?;
        Some(preview)
    }

    /// Of everything that is shown, so that two previews that say something else have two prints. The order
    /// in which people and accounts came is not part of it.
    fn print(&self, preview: &Preview) -> Option<Print> {
        #[derive(Serialize)]
        struct Shown<'a> {
            address: &'a str,
            ways: &'a Ways,
            closing: Closing,
            steps: Vec<&'a (MembershipId, Step)>,
            not_known: Vec<&'a AppAccount>,
            unread: usize,
            left_out: Vec<&'a AccountId>,
        }
        let mut steps: Vec<_> = preview.steps.iter().collect();
        steps.sort_by_key(|(person, _)| *person);
        let mut not_known: Vec<_> = preview.not_known.iter().collect();
        not_known.sort_by(|one, other| one.id.cmp(&other.id));
        let mut left_out: Vec<_> = preview.left_out.iter().collect();
        left_out.sort_unstable();
        let shown = Shown {
            address: self.address.as_str(),
            ways: &self.ways,
            closing: self.closing,
            steps,
            not_known,
            unread: preview.unread,
            left_out,
        };
        let mut hash = Context::new(&SHA256);
        hash.update(&serde_json::to_vec(&shown).ok()?);
        hash.finish().as_ref().try_into().ok().map(Print)
    }

    /// What is to be done for one person now. Their account is looked up by the app's id, by ours, and by
    /// their address for somebody who should have one. Others here are not known, so whether the account
    /// is just as much theirs is for [`App::beside`].
    pub async fn look_up(
        &self,
        sends: &impl Sends,
        person: &Person,
        now: OffsetDateTime,
    ) -> Result<Step, Fault> {
        let whose = |one: &AppAccount| matching::whose(person, one, &self.ways);
        let mut found = Vec::new();
        let mut is_missing = false;
        if let Some(id) = &person.account {
            let there = self.read_one(sends, id, now).await?;
            is_missing = there.is_none();
            found.extend(there.map(|read| read.account));
        }
        // One question about the whole list answers all others.
        let mut questions = Vec::new();
        if is_missing {
            // That it is gone is believed when the list does not have it either.
            questions.push(None);
        }
        if self.ways.external_ids != ExternalIds::NotKept {
            let has_ours = found
                .iter()
                .any(|one| whose(one) == Whose::Theirs(By::ExternalId));
            let filter = self.by_external_id(person);
            // There can be a second one, which whoever leaves would keep.
            if filter.is_some() || !has_ours || person.should == Should::HaveNone {
                questions.push(filter);
            }
        }
        if let Should::Have(profile) = &person.should
            && matching::compared(&profile.address).is_some()
            // Somebody whose account has the address holds it already.
            && !found.iter().any(|one| matching::has_their_address(person, one, &self.ways))
        {
            questions.extend(self.by_address(&profile.address));
        }
        if questions.contains(&None) {
            questions = vec![None];
        }
        let mut is_short = false;
        for filter in questions {
            let listing = self.search(sends, filter, now).await?;
            is_short |= !listing.is_whole();
            // Some apps know no such filter and send everybody.
            let accounts = listing.accounts.into_iter();
            found.extend(accounts.filter(|one| whose(one) != Whose::NotTheirs));
        }
        let mut ids = HashSet::new();
        found.retain(|account| ids.insert(account.id.clone()));
        Ok(match self.step_for(person, &found) {
            Step::Make(_) | Step::Nothing if is_short => Step::Unclear(Unclear::LeftOut),
            step => step,
        })
    }

    /// The step of one person who was looked up alone, with others here beside them: whoever has the same
    /// address, one of those that lead to the account ([`AppAccount::leads_from`]), or the id of it. When it
    /// is just as much theirs, or theirs alone, the step is [`Step::Unclear`]. Otherwise it is the same step,
    /// and says whose the strange addresses are, as a preview of all of them does.
    pub fn beside(&self, person: &Person, step: &Step, others: &[Person]) -> Step {
        let account = match step {
            Step::Unclear(Unclear::AnotherId(account)) => Some(account),
            Step::Unclear(_) | Step::Nothing => return step.clone(),
            _ => step.account(),
        };
        let others = others.iter().filter(|other| other.id != person.id);
        let people: Vec<_> = std::iter::once(person).chain(others).cloned().collect();
        let account = account.map(std::slice::from_ref);
        let accounts = account.unwrap_or_default();
        let (steps, _) = matching::steps(&people, accounts, &self.ways, self.closing);
        match steps.into_iter().next() {
            None | Some((_, Step::Make(_) | Step::Nothing)) => step.clone(),
            Some((_, among)) => among,
        }
    }

    /// The step for this person if these are all the accounts there are.
    pub(crate) fn step_for(&self, person: &Person, accounts: &[AppAccount]) -> Step {
        let alone = std::slice::from_ref(person);
        let (steps, _) = matching::steps(alone, accounts, &self.ways, self.closing);
        let step = steps.into_iter().next().map(|(_, step)| step);
        step.unwrap_or(Step::Nothing)
    }

    /// The question that finds our id, or the whole list.
    fn by_external_id(&self, person: &Person) -> Option<String> {
        let id = person.id.as_uuid();
        let is_found = self.ways.finds_by_external_id;
        is_found.then(|| format!("externalId eq \"{id}\""))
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
    ) -> Result<Listing, Fault> {
        let mut listing = Listing::of(filter);
        self.read_on(sends, &mut listing, now).await?;
        Ok(listing)
    }

    /// An account that was seen before, as it is now. None when it is gone, which is believed when the app
    /// does not show it in another way either.
    pub(crate) async fn read_again(
        &self,
        sends: &impl Sends,
        person: &Person,
        seen: &AppAccount,
        now: OffsetDateTime,
    ) -> Result<Option<Read>, Fault> {
        if let Some(read) = self.read_one(sends, &seen.id, now).await? {
            return Ok(Some(read));
        }
        let was_ours = |one: &AppAccount| {
            matching::whose(person, one, &self.ways) == Whose::Theirs(By::ExternalId)
        };
        // Our id finds only what has it.
        let filter = self.by_external_id(person).filter(|_| was_ours(seen));
        let listing = self.search(sends, filter, now).await?;
        let is_it = |one: &AppAccount| one.id == seen.id || was_ours(one) && one.is_open;
        if !listing.is_whole() || listing.accounts.iter().any(is_it) {
            return Err(Fault::NotSure);
        }
        Ok(None)
    }

    /// One account by the app's id. None when the app says that it is not there.
    pub(crate) async fn read_one(
        &self,
        sends: &impl Sends,
        id: &AccountId,
        now: OffsetDateTime,
    ) -> Result<Option<Read>, Fault> {
        let address = self.account_address(id)?;
        let answer = self.send(sends, Method::Get, address, None).await?;
        if reading::is_not_there(&answer) {
            return Ok(None);
        }
        // Something on the way says so, or an app in words of its own.
        if matches!(answer.status, 404 | 410) {
            return Err(Fault::NotSure);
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
