//! An app as it is set up, and what is asked of it.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use aws_lc_rs::digest::{Context, SHA256};
use hallkeep_core::MembershipId;
use hallkeep_core::provisioning::{Everybody, Who, compared};
use serde::Serialize;
use time::OffsetDateTime;
use url::{Host, Url};

use crate::matching::{Other, Places, Whose};
use crate::reading::{self, Asked, Read};
use crate::{
    AccountId, Answer, AppAccount, By, Closing, ExternalIds, Fault, FindsByAddress, LONGEST_ANSWER,
    Method, NotSent, Person, Preview, Print, Request, Sends, Should, Step, Token, Unclear, Ways,
    matching,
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
    needs_full_name: bool,
    /// What answers a question about the whole list, instead of the app.
    list: Option<Arc<List>>,
}

/// What was found for one person.
#[derive(Default)]
struct Found {
    accounts: Vec<AppAccount>,
    /// Whether the app left accounts out of an answer.
    is_short: bool,
    /// Whether only its whole list could say that there is no other one.
    is_part: bool,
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

    /// Whether the app has answered anything yet, which is lost when the list is begun anew.
    pub fn has_begun(&self) -> bool {
        self.pages > 0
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

/// A list that came to its end, for many people. Whatever leads to an account in it is looked up, and not each
/// account held against each person.
pub struct List {
    accounts: Vec<AppAccount>,
    places: Places,
    is_whole: bool,
}

impl fmt::Debug for List {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "List({}, whole: {})", self.accounts.len(), self.is_whole)
    }
}

impl List {
    /// None for a part of one.
    pub fn of(listing: Listing) -> Option<Self> {
        let is_whole = listing.is_whole();
        let is_over = listing.is_over && listing.filter.is_none();
        is_over.then(|| Self {
            places: Places::of(&listing.accounts),
            accounts: listing.accounts,
            is_whole,
        })
    }

    fn led_to(&self, person: &Person) -> Vec<AppAccount> {
        let all = self.places.led_to(person).into_iter();
        all.filter_map(|at| self.accounts.get(at).cloned())
            .collect()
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
    ///
    /// `needs_full_name` says that the app cannot do without a first and a last name.
    pub fn new(
        address: &str,
        token: Token,
        ways: Ways,
        closing: Closing,
        needs_full_name: bool,
    ) -> Result<Self, Fault> {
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
            needs_full_name,
            list: None,
        })
    }

    /// Whether somebody's account is looked for in its whole list, since it cannot be asked for one id or address.
    pub fn asks_for_whole_list(&self) -> bool {
        let by_id =
            self.ways.external_ids == ExternalIds::NotKept || self.ways.finds_by_external_id;
        !by_id || self.ways.finds_by_address == FindsByAddress::Never
    }

    /// The same app, which is not asked for its whole list to find somebody's account, since this was read a while
    /// ago. An account that came since is not in it. So it is for whoever is to get a first one, and what became of
    /// making that is always asked of the app itself.
    pub fn with_list(self, list: Arc<List>) -> Self {
        Self {
            list: Some(list),
            ..self
        }
    }

    pub(crate) fn without_list(&self) -> Self {
        Self {
            list: None,
            ..self.clone()
        }
    }

    pub fn ways(&self) -> &Ways {
        &self.ways
    }

    pub fn closing(&self) -> Closing {
        self.closing
    }

    /// The same app, where an account is turned off for now, also when closing is deleting. It is for one that a person has
    /// to say yes to first.
    pub fn turning_off(&self) -> Self {
        Self {
            closing: Closing::Deactivate,
            ..self.clone()
        }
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

    /// Whether the account that is known as this person's is there and still theirs. It is for a new token: some
    /// apps have one address for all their customers, and the same id is somebody else's with another one.
    pub async fn still_has(
        &self,
        sends: &impl Sends,
        person: &Person,
        now: OffsetDateTime,
    ) -> Result<bool, Fault> {
        let Some(id) = &person.account else {
            return Ok(false);
        };
        let there = self.read_one(sends, id, now).await?;
        Ok(there.is_some_and(|there| {
            let whose = matching::whose(person, &there.account, &self.ways);
            matches!(whose, Whose::Theirs(By::ExternalId | By::Account))
        }))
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
    ///
    /// Everybody else is there so that no account is taken for one of these people's that is just as much
    /// somebody else's, who need not have the app. They are named, and get no step.
    pub fn preview(
        &self,
        people: &[Person],
        everybody: &Everybody,
        listing: &Listing,
    ) -> Option<Preview> {
        if !listing.is_over || listing.filter.is_some() {
            return None;
        }
        let others = matching::others(everybody, people, &listing.accounts);
        let (mut steps, not_known) = self.steps(people, &others, &listing.accounts);
        for (person, (_, step)) in people.iter().zip(&mut steps) {
            let is_missing = person
                .account
                .as_ref()
                .is_some_and(|id| !listing.ids.contains(id) && !listing.gone.contains(id));
            // Whoever is to get one is looked up once more before it is made.
            let is_doubtful = match step {
                Step::Nothing => is_missing || listing.unread() > 0,
                // Without a question for them alone, that finds no more than this list.
                Step::Make(_) | Step::Unclear(Unclear::NoFullName) => {
                    is_missing || listing.unread() > 0 && self.asks_for_whole_list()
                }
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

    /// What [`App::look_at`] says, for all of these and by the list.
    pub fn steps_alone(
        &self,
        people: &[Person],
        everybody: &Everybody,
        listing: &Listing,
    ) -> Vec<Step> {
        let by_id: HashMap<_, _> = listing.accounts.iter().map(|one| (&one.id, one)).collect();
        let step = |person: &Person| {
            let Some(id) = &person.account else {
                return Step::Nothing;
            };
            // Where the list is not whole, the preview says so of whoever seems to have none.
            let Some(account) = by_id.get(id) else {
                return Step::Nothing;
            };
            self.step_alone(person, everybody, account)
        };
        people.iter().map(step).collect()
    }

    /// The same preview with these steps in the place of what it says of these people. The accounts with these ids are
    /// in them.
    pub fn with_steps(
        &self,
        mut preview: Preview,
        mut steps: HashMap<MembershipId, Step>,
        accounts: &HashSet<AccountId>,
    ) -> Option<Preview> {
        for (person, step) in &mut preview.steps {
            if let Some(other) = steps.remove(person) {
                *step = other;
            }
        }
        preview.not_known.retain(|one| !accounts.contains(&one.id));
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
            needs_full_name: bool,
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
            needs_full_name: self.needs_full_name,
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
    /// their address for somebody who should have one. It says what a preview of all says, and names whom that
    /// names, since both hold every account that was found against everybody.
    ///
    /// One thing is left to the next preview. Where the app cannot be asked for an id or an address, only its
    /// whole list would show a second account beside a known one that has it. That is not read for a step that
    /// waits for nobody. As soon as somebody would be asked, it is read, so that they are told all of it.
    pub async fn look_up(
        &self,
        sends: &impl Sends,
        person: &Person,
        everybody: &Everybody,
        now: OffsetDateTime,
    ) -> Result<Step, Fault> {
        let mut found = self.find(sends, person, now).await?;
        let alone = std::slice::from_ref(person);
        let others = matching::others(everybody, alone, &found.accounts);
        let step = self.of_found(person, &others, &found);
        if !found.is_part || !matches!(step, Step::Unclear(_)) && !step.waits_for_a_person() {
            return Ok(step);
        }
        self.add_to(&mut found, sends, person, None, now).await?;
        let others = matching::others(everybody, alone, &found.accounts);
        Ok(self.of_found(person, &others, &found))
    }

    /// The same about the one account that this person is held to have, whatever else leads to another. It is for an
    /// account that somebody was asked about for them.
    pub async fn look_at(
        &self,
        sends: &impl Sends,
        person: &Person,
        everybody: &Everybody,
        now: OffsetDateTime,
    ) -> Result<Step, Fault> {
        let Some(id) = &person.account else {
            return Ok(Step::Nothing);
        };
        let there = match self.read_one(sends, id, now).await? {
            Some(read) => read.account,
            None => {
                // That it is gone is believed when the list does not have it either.
                let listing = self.search(sends, None, now).await?;
                let is_whole = listing.is_whole();
                match listing.accounts.into_iter().find(|one| one.id == *id) {
                    Some(account) => account,
                    None if is_whole => return Ok(Step::Nothing),
                    None => return Ok(Step::Unclear(Unclear::LeftOut)),
                }
            }
        };
        Ok(self.step_alone(person, everybody, &there))
    }

    fn step_alone(&self, person: &Person, everybody: &Everybody, account: &AppAccount) -> Step {
        let (alone, account) = (std::slice::from_ref(person), std::slice::from_ref(account));
        let others = matching::others(everybody, alone, account);
        self.step_among(person, &others, account)
    }

    /// The same without the others, for whoever has asked about them before.
    pub(crate) async fn look_up_alone(
        &self,
        sends: &impl Sends,
        person: &Person,
        now: OffsetDateTime,
    ) -> Result<Step, Fault> {
        let found = self.find(sends, person, now).await?;
        Ok(self.of_found(person, &[], &found))
    }

    fn of_found(&self, person: &Person, others: &[Other], found: &Found) -> Step {
        match self.step_among(person, others, &found.accounts) {
            Step::Make(_) | Step::Nothing | Step::Unclear(Unclear::NoFullName)
                if found.is_short =>
            {
                Step::Unclear(Unclear::LeftOut)
            }
            step => step,
        }
    }

    /// The accounts that something leads to from this person.
    async fn find(
        &self,
        sends: &impl Sends,
        person: &Person,
        now: OffsetDateTime,
    ) -> Result<Found, Fault> {
        let mut found = Found::default();
        // One question about the whole list answers all others.
        let mut questions = Vec::new();
        if let Some(id) = &person.account {
            match self.read_one(sends, id, now).await? {
                Some(read) => found.accounts.push(read.account),
                // That it is gone is believed when the list does not have it either.
                None => questions.push(None),
            }
        }
        let known = found.accounts.first();
        if self.ways.external_ids != ExternalIds::NotKept {
            let has_ours = known.is_some_and(|one| {
                matching::whose(person, one, &self.ways) == Whose::Theirs(By::ExternalId)
            });
            let filter = self.by_external_id(person);
            // There can be a second one, which whoever leaves would keep.
            if filter.is_some() || !has_ours || person.should == Should::HaveNone {
                questions.push(filter);
            } else {
                found.is_part = true;
            }
        }
        if let Should::Have(profile) = &person.should
            && compared(&profile.address).is_some()
        {
            let has_it =
                known.is_some_and(|one| matching::has_their_address(person, one, &self.ways));
            for filter in self.by_address(&profile.address) {
                // Another one can have the address as well, and be somebody else's.
                if filter.is_some() || !has_it {
                    questions.push(filter);
                } else {
                    found.is_part = true;
                }
            }
        }
        if let Should::Have(profile) = &person.should
            && let Some(name) = &profile.user_name
            && self.ways.keeps_user_name
        {
            let has_it = known.is_some_and(|one| matching::has_their_name(person, one, &self.ways));
            match self.ways.finds_by_address {
                FindsByAddress::Never if has_it => found.is_part = true,
                FindsByAddress::Never => questions.push(None),
                FindsByAddress::Standard | FindsByAddress::Email => {
                    let name = serde_json::Value::from(name.as_str());
                    questions.push(Some(format!("userName eq {name}")));
                }
            }
        }
        if questions.contains(&None) {
            questions = vec![None];
        }
        for filter in questions {
            self.add_to(&mut found, sends, person, filter, now).await?;
        }
        if person.should == Should::HaveNone && self.closing == Closing::Delete {
            // A list can say less than the account does, and what is deleted is the very account that was seen.
            for one in &mut found.accounts {
                let is_ours = |account: &AppAccount| {
                    matching::whose(person, account, &self.ways) == Whose::Theirs(By::ExternalId)
                };
                if person.account.as_ref() != Some(&one.id)
                    && let Some(read) = self.read_one(sends, &one.id, now).await?
                    // By itself it can say less as well. That is no reason to forget whose it is.
                    && (is_ours(&read.account) || !is_ours(one))
                {
                    *one = read.account;
                }
            }
        }
        Ok(found)
    }

    /// Asks one question more.
    async fn add_to(
        &self,
        found: &mut Found,
        sends: &impl Sends,
        person: &Person,
        filter: Option<String>,
        now: OffsetDateTime,
    ) -> Result<(), Fault> {
        found.is_part &= filter.is_some();
        let accounts = match &self.list {
            Some(list) if filter.is_none() => {
                found.is_short |= !list.is_whole;
                list.led_to(person)
            }
            _ => {
                let listing = self.search(sends, filter, now).await?;
                found.is_short |= !listing.is_whole();
                listing.accounts
            }
        };
        for account in accounts {
            // Some apps know no such filter and send everybody.
            let is_led_to = matching::whose(person, &account, &self.ways) != Whose::NotTheirs
                || matching::is_in_the_way(person, &account, &self.ways);
            if is_led_to && !found.accounts.iter().any(|one| one.id == account.id) {
                found.accounts.push(account);
            }
        }
        Ok(())
    }

    /// A step that was worked out before, held against everybody as they are now. When the account is just as
    /// much somebody else's by now, or theirs alone, it is [`Step::Unclear`]. Otherwise it is the same step, and
    /// says whose the strange addresses are now.
    ///
    /// It is asked right before [`App::take`], which knows nobody but the one person. That is no doubled work: the
    /// step came with everybody of then, and a yes can be an hour old. When this one names somebody whom that one
    /// did not, the yes was to something else, and a person is asked again.
    pub fn beside(&self, person: &Person, step: &Step, everybody: &Everybody) -> Step {
        let account = match step {
            Step::Unclear(Unclear::AnotherId(account)) => Some(account),
            // Nothing is done for any of these.
            Step::Unclear(_) | Step::Nothing | Step::NotTheirs(_) => return step.clone(),
            _ => step.account(),
        };
        let accounts = account.map(std::slice::from_ref).unwrap_or_default();
        let others = matching::others(everybody, std::slice::from_ref(person), accounts);
        match self.step_among(person, &others, accounts) {
            Step::Make(_) | Step::Nothing => step.clone(),
            among => among,
        }
    }

    /// Whether a yes to one step for this person is good for what was found just now: it is the same account, and
    /// it would still be this step beside everybody as they are now. So nobody is named whom the yes did not name.
    /// Whether the account itself has changed, [`App::take`] sees.
    pub fn is_agreed(
        &self,
        person: &Person,
        agreed: &Step,
        found: &Step,
        everybody: &Everybody,
    ) -> bool {
        let is_the_same = found.account().map(|one| &one.id) == agreed.account().map(|one| &one.id);
        found.account().is_some()
            && is_the_same
            && self.beside(person, agreed, everybody) == *agreed
    }

    /// Who here has to do with an account that is in no step: it is known as theirs, or has their address or their
    /// id. Nobody, for one that Hallkeep knows nothing of.
    pub fn of_whom(account: &AppAccount, everybody: &Everybody) -> Vec<Who> {
        let others = matching::others(everybody, &[], std::slice::from_ref(account));
        let mut all: Vec<_> = others.iter().map(Other::who).collect();
        all.sort_unstable();
        all
    }

    /// The step for this person if these are all the accounts there are.
    pub(crate) fn step_for(&self, person: &Person, accounts: &[AppAccount]) -> Step {
        self.step_among(person, &[], accounts)
    }

    pub(crate) fn step_among(
        &self,
        person: &Person,
        others: &[Other],
        accounts: &[AppAccount],
    ) -> Step {
        let (steps, _) = self.steps(std::slice::from_ref(person), others, accounts);
        let step = steps.into_iter().next().map(|(_, step)| step);
        step.unwrap_or(Step::Nothing)
    }

    fn steps(
        &self,
        people: &[Person],
        others: &[Other],
        accounts: &[AppAccount],
    ) -> (Vec<(MembershipId, Step)>, Vec<AppAccount>) {
        let (mut steps, not_known) =
            matching::steps(people, others, accounts, &self.ways, self.closing);
        for (_, step) in &mut steps {
            if let Step::Make(profile) = step
                && self.needs_full_name
                && !matches!(profile.in_two(), (Some(_), Some(_)))
            {
                *step = Step::Unclear(Unclear::NoFullName);
            }
        }
        (steps, not_known)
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
