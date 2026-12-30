//! The outside logins of a file, and what the sign-in rules become with them (ticket 44, part 7).
//!
//! A file turns one off and never on: whoever runs the other server can come in as anybody who is connected to it, so
//! an owner does that, who is there and has read what it does.

use std::collections::BTreeSet;

use super::{At, Found, Work, entry};
use crate::plans::{
    Does, Kind, LoginCalled, LoginKind, Mark, Misfit, PlanEntry, Setup, Spot, Step,
    WantedOutsideLogin, WantedRules,
};
use crate::{
    Change, GOOGLE_COMPANY, MOST_OUTSIDE_LOGINS, Method, NewOutsideLogin, OrganizationFailure,
    OutsideKind, OutsideLoginChange, OutsideLoginFailure, OutsideLoginId, OutsideLoginSettings,
    Rules, RulesChange, RulesFault, SamlHistory, TheirSamlChange,
};

impl LoginCalled {
    /// Where it stands in a file, as an editor has it.
    pub fn place(&self) -> String {
        let text = self.text();
        let plain = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-');
        if text.chars().all(plain) {
            format!("outside_logins.{text}")
        } else {
            format!("outside_logins.\"{text}\"")
        }
    }
}

impl WantedOutsideLogin {
    /// What it says as a change, and all of that where nothing differs.
    pub fn change(&self) -> OutsideLoginChange {
        fn is<T: Clone>(said: Option<&At<T>>) -> Option<T> {
            said.map(|said| said.is.clone())
        }
        let or_none = |said: Option<&At<String>>| {
            is(said).map(|said| Some(said).filter(|said| !said.is_empty()))
        };
        let by_saml = self.kind.is == LoginKind::Saml;
        OutsideLoginChange {
            title: match &self.called {
                LoginCalled::Title(title) => Some(title.clone()),
                LoginCalled::Id(_) => None,
            },
            client_id: is(self.client_id.as_ref()),
            secret: None,
            only: is(self.only.as_ref()),
            lets_in: is(self.lets_in.as_ref()),
            saml: TheirSamlChange {
                issuer: is(self.issuer.as_ref()).filter(|_| by_saml),
                sign_in: is(self.saml.sign_in.as_ref()),
                certificates: is(self.saml.certificates.as_ref()),
                address_in: or_none(self.saml.address_in.as_ref()),
                name_in: or_none(self.saml.name_in.as_ref()),
                // Only one in use has to be told, of which no file says whom it believes.
                taken_because: None,
            },
        }
    }

    /// Where the file has this setting, or the login itself where it does not say it.
    pub fn spot_at(&self, setting: &str) -> Spot {
        fn at<T>(said: Option<&At<T>>) -> Option<Spot> {
            said.map(|said| said.spot)
        }
        let saml = &self.saml;
        let found = match setting {
            "kind" => Some(self.kind.spot),
            "issuer" => at(self.issuer.as_ref()),
            "client_id" => at(self.client_id.as_ref()),
            "only_domain" | "only_with" => at(self.only.as_ref()),
            "lets_in" => at(self.lets_in.as_ref()),
            "saml.sign_in_address" => at(saml.sign_in.as_ref()),
            "saml.certificates" => at(saml.certificates.as_ref()),
            "saml.address_attribute" => at(saml.address_in.as_ref()),
            "saml.name_attribute" => at(saml.name_in.as_ref()),
            _ => None,
        };
        found.unwrap_or(self.spot)
    }

    /// The setting that this is about. None for the login as a whole.
    fn setting_of(&self, why: OutsideLoginFailure) -> Option<&'static str> {
        let only = match self.kind.is {
            LoginKind::Google => "only_domain",
            _ => "only_with",
        };
        match why {
            OutsideLoginFailure::AnotherServer | OutsideLoginFailure::SameServer => Some("issuer"),
            OutsideLoginFailure::OpenToTheWorld if self.lets_in.is_none() => Some(only),
            OutsideLoginFailure::OpenToTheWorld => Some("lets_in"),
            OutsideLoginFailure::CannotNarrow => Some(only),
            _ => None,
        }
    }
}

/// With the names that the settings have in a file. For its own claim Google has a setting that says just the domain.
fn as_in_a_file(kind: &OutsideKind, changes: Vec<Change>) -> Vec<Change> {
    let domain = |text: &str| {
        let of_google = text.strip_prefix(GOOGLE_COMPANY);
        let domain = of_google.and_then(|text| text.strip_prefix(": "));
        domain.unwrap_or(text).to_owned()
    };
    let one = |change: Change| match (change.field.as_str(), kind) {
        ("only", OutsideKind::Google) => Change {
            field: "only_domain".to_owned(),
            from: domain(&change.from),
            to: domain(&change.to),
        },
        ("only", _) => Change {
            field: "only_with".to_owned(),
            ..change
        },
        _ => change,
    };
    changes.into_iter().map(one).collect()
}

/// All that a plan rests on. When somebody last tried it or signed in by it changes nothing that a file says.
fn as_set(login: &OutsideLoginSettings) -> String {
    let mut login = OutsideLoginSettings {
        tried_at: None,
        has_secret: false,
        version: 0,
        ..login.clone()
    };
    if let OutsideKind::Saml(server) = &mut login.kind {
        *server.history = SamlHistory::default();
        for one in &mut server.certificates {
            // Who added it is called otherwise one day.
            one.added_by = None;
            one.last_signed_at = None;
            one.last_tried_by = None;
        }
    }
    format!("{login:?}")
}

fn is_one_on(setup: &Setup) -> bool {
    setup.outside_logins.values().any(|login| login.on)
}

/// Why no file makes these the rules, by which no means of a person's own opens anything. As they are they stay, so an
/// export fits. The same is asked again of whoever applies it, by the store.
fn nothing_own(was: &Rules, is: &Rules) -> Option<Misfit> {
    let ways = |rules: &Rules| (rules.methods.clone(), rules.second_step);
    if !is.take_nothing_own() || !was.are_unread() && ways(was) == ways(is) {
        None
    } else if is.take_only_outside() {
        Some(Misfit::OnlyOutsideByOwner)
    } else {
        Some(Misfit::OnlyLoginOfApp)
    }
}

impl Work<'_> {
    /// They come before the rules, which follow the last one that goes off, and what goes comes before what is new,
    /// so that one can take the place of another.
    pub(super) fn outside_logins(&mut self) {
        let logins = &self.wanted.outside_logins;
        let mut said = BTreeSet::new();
        let found: Vec<_> = logins
            .iter()
            .map(|one| self.find_login(one, &mut said))
            .collect();
        self.logins_not_named();
        for (login, found) in logins.iter().zip(found) {
            match found {
                Some(Found::There(id)) => self.change_login(login, id),
                Some(Found::New(id)) => self.new_login(login, id),
                None => {}
            }
        }
    }

    fn find_login(
        &mut self,
        wanted: &WantedOutsideLogin,
        said: &mut BTreeSet<OutsideLoginId>,
    ) -> Option<Found<OutsideLoginId>> {
        if !self.goes_on(1 + self.was.outside_logins.len()) {
            return None;
        }
        let at = wanted.called.place();
        self.looked_at(at.clone(), None, None);
        let is = self.login_there(&wanted.called, wanted.spot, &at)?;
        let before = wanted.renamed_from.as_ref();
        let was = match before {
            Some(before) => {
                self.login_there(&before.is, before.spot, &format!("{at}.renamed_from"))?
            }
            None => None,
        };
        // An id is given out and never chosen.
        if let (LoginCalled::Id(_), None) = (&wanted.called, is) {
            self.fault(wanted.spot, &at, Misfit::NoOutsideLogin);
            return None;
        }
        if (is, before) == (None, None) {
            let renamed = self.renamed_by_hand(wanted);
            if !renamed.is_empty() {
                let marks = renamed.iter().map(|id| Mark::OutsideLogin(*id));
                // Nothing more is said of them, as if the file named them.
                self.marks.extend(marks);
                let there = renamed
                    .iter()
                    .filter_map(|id| self.was.outside_logins.get(id));
                let renamed = there.map(|login| self.was.login_called(login)).collect();
                self.fault(wanted.spot, &at, Misfit::LoginRenamed(renamed));
                return None;
            }
        }
        let found = self.found(
            &at,
            before.map(|one| one.spot),
            (is, was),
            OutsideLoginId::new,
        )?;
        let (Found::There(id) | Found::New(id)) = found;
        // By its title and by its id.
        if !said.insert(id) {
            self.fault(wanted.spot, &at, Misfit::LoginTwice);
            return None;
        }
        self.look_at_login(id, at.clone());
        self.mark(Mark::OutsideLogin(id), wanted.spot, &at);
        Some(found)
    }

    /// What this file set and names nowhere now, where this entry can be it: of its kind, and at no other server.
    fn renamed_by_hand(&self, wanted: &WantedOutsideLogin) -> Vec<OutsideLoginId> {
        let is_called = |called: &LoginCalled, login: &OutsideLoginSettings| match called {
            LoginCalled::Title(title) => *title == login.title,
            LoginCalled::Id(id) => *id == login.id,
        };
        let is_named = |login: &OutsideLoginSettings| {
            self.wanted.outside_logins.iter().any(|one| {
                let before = one.renamed_from.iter().map(|before| &before.is);
                let mut names = before.chain([&one.called]);
                names.any(|called| is_called(called, login))
            })
        };
        let can_be = |login: &OutsideLoginSettings| {
            let says = wanted.issuer.as_ref().map(|issuer| issuer.is.as_str());
            let is_other =
                matches!((says, login.kind.issuer()), (Some(says), Some(is)) if says != is);
            login.kind.as_str() == wanted.kind.is.as_str() && !is_other
        };
        let set = self.was.marks.iter().filter_map(|(mark, file)| match mark {
            Mark::OutsideLogin(id) if self.is_ours(file) => self.was.outside_logins.get(id),
            _ => None,
        });
        set.filter(|login| can_be(login) && !is_named(login))
            .map(|login| login.id)
            .collect()
    }

    /// The one that is called so, if there is one. None outside when several are.
    fn login_there(
        &mut self,
        called: &LoginCalled,
        spot: Spot,
        at: &str,
    ) -> Option<Option<OutsideLoginId>> {
        let there = &self.was.outside_logins;
        let title = match called {
            LoginCalled::Id(id) => return Some(there.get(id).map(|one| one.id)),
            LoginCalled::Title(title) => title,
        };
        let mut found = there.values().filter(|one| one.title == *title);
        let one = found.next().map(|one| one.id);
        if found.next().is_some() {
            self.fault(spot, at, Misfit::SeveralLogins(title.clone()));
            return None;
        }
        Some(one)
    }

    fn look_at_login(&mut self, id: OutsideLoginId, at: String) {
        if let Some(there) = self.was.outside_logins.get(&id) {
            self.looked_at(at, Some(as_set(there)), Some(Mark::OutsideLogin(id)));
        }
    }

    /// Those that this file set before and does not name now.
    fn logins_not_named(&mut self) {
        let marks = self.was.marks.iter();
        let gone = marks.filter_map(|(mark, file)| match mark {
            Mark::OutsideLogin(id) if self.is_ours(file) && !self.marks.contains(mark) => Some(*id),
            _ => None,
        });
        for id in gone.collect::<Vec<_>>() {
            if !self.goes_on(1) {
                return;
            }
            self.login_goes(id);
        }
    }

    fn login_goes(&mut self, id: OutsideLoginId) {
        let Some(there) = self.was.outside_logins.get(&id) else {
            return;
        };
        let called = self.was.login_called(there);
        let at = called.place();
        self.look_at_login(id, at.clone());
        if there.on && self.wanted.allow_remove {
            self.login_goes_off(id, &called, &at);
        }
        let entry = entry(
            Does::Remove,
            Kind::OutsideLogin,
            at,
            &called.text(),
            &there.title,
        );
        let step = Step::RemoveOutsideLogin(id);
        if self.is_removed(Mark::OutsideLogin(id), step, entry) {
            self.is.outside_logins.remove(&id);
        }
    }

    /// One that is open to the customers of an app does not go with the accounts that their people connected. Asked once
    /// all else is known, since an app that goes takes along that the login is open to it.
    pub(super) fn open_logins_stay(&mut self) {
        let goes = self.steps.iter().filter_map(|step| match step {
            Step::RemoveOutsideLogin(id) => self.was.outside_logins.get(id),
            _ => None,
        });
        let mut open = Vec::new();
        for login in goes {
            let at = self.was.login_called(login).place();
            let stay = login.customers_of.iter();
            for app in stay.filter(|app| self.is.apps.contains_key(&app.id)) {
                open.push((at.clone(), Misfit::LoginOpenTo(login.id, app.clone())));
            }
        }
        for (at, why) in open {
            self.fault(Spot::default(), &at, why);
        }
    }

    /// Nobody comes in by it from then on. When it is the last one that is on, the rules take none any more.
    fn login_goes_off(&mut self, id: OutsideLoginId, called: &LoginCalled, at: &str) {
        let Some(login) = self.is.outside_logins.get_mut(&id) else {
            return;
        };
        login.on = false;
        let entry = PlanEntry {
            changes: vec![Change {
                field: "enabled".to_owned(),
                from: "true".to_owned(),
                to: "false".to_owned(),
            }],
            ..entry(
                Does::Change,
                Kind::OutsideLogin,
                at.to_owned(),
                &called.text(),
                &login.title,
            )
        };
        if !is_one_on(&self.is)
            && let Some(change) = self.is.rules.without_outside()
            && let Ok((rules, _)) = self.is.rules.changed(&change)
        {
            self.is.rules = rules;
        }
        self.tell(Step::TurnOffOutsideLogin(id), entry);
    }

    fn login_misfit(&mut self, wanted: &WantedOutsideLogin, at: &str, why: OutsideLoginFailure) {
        let (spot, at) = match wanted.setting_of(why) {
            Some(setting) => (wanted.spot_at(setting), format!("{at}.{setting}")),
            None => (wanted.spot, at.to_owned()),
        };
        self.fault(spot, &at, Misfit::OutsideLogin(why));
    }

    fn change_login(&mut self, wanted: &WantedOutsideLogin, id: OutsideLoginId) {
        let at = wanted.called.place();
        let Some(there) = self.was.outside_logins.get(&id) else {
            return;
        };
        let is_of = LoginKind::ALL
            .iter()
            .find(|kind| kind.as_str() == there.kind.as_str());
        if let Some(is_of) = is_of.filter(|kind| **kind != wanted.kind.is) {
            let of = format!("{at}.kind");
            self.fault(wanted.kind.spot, &of, Misfit::LoginOfKind(*is_of));
            return;
        }
        // What a server by SAML calls itself may be said later, so that is looked at with the rest.
        if let (OutsideKind::OpenId { issuer }, Some(said)) = (&there.kind, &wanted.issuer)
            && *issuer != said.is
        {
            self.login_misfit(wanted, &at, OutsideLoginFailure::AnotherServer);
        }
        match &wanted.enabled {
            Some(said) if said.is && !there.on => {
                let of = format!("{at}.enabled");
                self.fault(said.spot, &of, Misfit::LoginOnByOwner(Some(id)));
            }
            Some(said) if !said.is && there.on => {
                self.login_goes_off(id, &wanted.called, &at);
            }
            _ => {}
        }
        let Some(mut login) = self.is.outside_logins.get(&id).cloned() else {
            return;
        };
        let change = wanted.change();
        // Whether somebody is connected to one that is off, only the store knows. It says the same then.
        let server = login.kind.saml().filter(|_| there.on);
        if let Some(of) = server.and_then(|server| server.believes_another(&change.saml)) {
            let of = format!("saml.{of}");
            let why = Misfit::OutsideLogin(OutsideLoginFailure::NotByFile);
            return self.fault(wanted.spot_at(&of), &format!("{at}.{of}"), why);
        }
        let changes = match login.apply(&change) {
            Ok(changes) => changes,
            Err(why) => return self.login_misfit(wanted, &at, why),
        };
        if changes.is_empty() {
            return;
        }
        let entry = PlanEntry {
            changes: as_in_a_file(&login.kind, changes),
            ..entry(
                Does::Change,
                Kind::OutsideLogin,
                at.clone(),
                &wanted.called.text(),
                &login.title,
            )
        };
        self.tell(Step::ChangeOutsideLogin(id, Box::new(change)), entry);
        self.keep_login(wanted, &at, login);
    }

    fn new_login(&mut self, wanted: &WantedOutsideLogin, id: OutsideLoginId) {
        let at = wanted.called.place();
        let issuer = wanted.issuer.as_ref().map(|issuer| issuer.is.as_str());
        let Some(kind) = wanted.kind.is.of(issuer) else {
            let of = format!("{at}.issuer");
            return self.fault(wanted.spot, &of, Misfit::NeededForLogin);
        };
        if let Some(said) = wanted.enabled.as_ref().filter(|said| said.is) {
            let of = format!("{at}.enabled");
            self.fault(said.spot, &of, Misfit::LoginOnByOwner(None));
        }
        let mut login = OutsideLoginSettings::new(id, kind.clone(), self.now);
        let set = wanted.change();
        let said = match login.apply(&set) {
            Ok(changes) => changes,
            Err(why) => return self.login_misfit(wanted, &at, why),
        };
        let is = |field: &str, to: &str| Change {
            field: field.to_owned(),
            from: String::new(),
            to: to.to_owned(),
        };
        let mut changes = vec![is("kind", kind.as_str())];
        changes.extend(kind.issuer().map(|issuer| is("issuer", issuer)));
        let said = said.into_iter().filter(|one| one.field != "title");
        changes.extend(as_in_a_file(&kind, said.collect()));
        let entry = PlanEntry {
            changes,
            ..entry(
                Does::Add,
                Kind::OutsideLogin,
                at.clone(),
                &wanted.called.text(),
                &login.title,
            )
        };
        let new = NewOutsideLogin { id, kind, set };
        self.tell(Step::AddOutsideLogin(Box::new(new)), entry);
        self.keep_login(wanted, &at, login);
    }

    /// As it becomes, once it goes with the others.
    fn keep_login(&mut self, wanted: &WantedOutsideLogin, at: &str, login: OutsideLoginSettings) {
        let by_saml = |one: &OutsideLoginSettings| {
            let server = one.kind.saml();
            server.and_then(|server| server.issuer.clone())
        };
        let issuer = by_saml(&login);
        let mut others = self.is.outside_logins.values();
        let is_taken = others.any(|one| one.id != login.id && by_saml(one) == issuer);
        if issuer.is_some() && is_taken {
            self.login_misfit(wanted, at, OutsideLoginFailure::SameServer);
        }
        self.is.outside_logins.insert(login.id, login);
        if u32::try_from(self.is.outside_logins.len()).is_ok_and(|all| all > MOST_OUTSIDE_LOGINS) {
            self.login_misfit(wanted, at, OutsideLoginFailure::TooMany);
        }
    }

    /// What the file says of the rules, and what becomes of them when the last outside login goes off, in one entry.
    pub(super) fn rules(&mut self, wanted: Option<&WantedRules>) {
        const AT: &str = "rules";
        // As they are once the logins of the plan are off.
        let then = self.is.rules.clone();
        let went_off = then != self.was.rules;
        if wanted.is_none() && !went_off {
            return;
        }
        if let Some(wanted) = wanted {
            self.mark(Mark::Rules, wanted.spot, AT);
        }
        let was = format!("{:?} {}", self.was.rules, is_one_on(self.was));
        self.looked_at(AT.to_owned(), Some(was), Some(Mark::Rules));
        let (spot, change) = wanted.map_or_else(Default::default, |wanted| {
            (wanted.spot, wanted.change.clone())
        });
        let (becomes, own) = match then.changed(&change) {
            Ok(changed) => changed,
            Err(why) => {
                let why = match why {
                    OrganizationFailure::RulesNobodyMeets(fault) => Misfit::RulesNobodyMeets(fault),
                    OrganizationFailure::RulesUnread => Misfit::RulesUnread,
                    // Nothing else comes of it.
                    _ => Misfit::RulesNobodyMeets(RulesFault::NoMethod),
                };
                return self.fault(spot, AT, why);
            }
        };
        let why = nothing_own(&then, &becomes).map(|why| ("methods", why));
        if let Some((of, why)) = why.or_else(|| self.against_logins(&then, &becomes, went_off)) {
            return self.fault(spot, &format!("{AT}.{of}"), why);
        }
        let changes = if went_off {
            let whole = self.was.rules.changed(&RulesChange {
                methods: Some(becomes.methods.clone()),
                // They go with the rule that everybody comes through the login.
                owners_with_passkey: None,
                second_step: Some(becomes.second_step),
                idle_minutes: Some(becomes.idle_minutes),
                longest_hours: Some(becomes.longest_hours),
            });
            whole.map_or_else(|_| own.clone(), |(_, changes)| changes)
        } else {
            own.clone()
        };
        self.is.rules = becomes;
        if changes.is_empty() {
            return;
        }
        let called = &self.was.settings.organization;
        let entry = PlanEntry {
            changes,
            ..entry(
                Does::Change,
                Kind::SignInRules,
                AT.to_owned(),
                &called.name,
                &called.title,
            )
        };
        if own.is_empty() {
            // The login that goes off takes the rules with it.
            self.tell_of(entry);
        } else {
            self.tell(Step::ChangeRules(change), entry);
        }
    }

    /// Why these rules do not go with the logins that are on in the end. Turned on by hand, one had the rules take it.
    fn against_logins(
        &self,
        was: &Rules,
        is: &Rules,
        went_off: bool,
    ) -> Option<(&'static str, Misfit)> {
        let takes = |rules: &Rules| rules.methods.contains(&Method::OutsideLogin);
        if !is_one_on(&self.is) {
            let is_back = went_off && takes(is);
            return is_back.then_some(("methods", Misfit::OutsideGoesOff));
        }
        if is.second_step && !was.second_step {
            Some(("second_step", Misfit::SecondStepWithOutside))
        } else if takes(was) && !takes(is) {
            Some(("methods", Misfit::OutsideStillOn))
        } else {
            None
        }
    }
}
