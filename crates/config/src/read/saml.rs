//! How an app uses SAML, as a file says it. Whether a certificate is one, and whether an address can be
//! answered at, only the server knows (`SamlSetup` in `core`).

use hallkeep_core::{
    LONGEST_SAML_URI, MOST_SAML_ATTRIBUTES, SamlAddress, SamlAttribute, SamlCertificate,
    SamlNameFormat, SamlNameFrom, SamlNamingChange, SamlSigned, SamlSource, WantedSaml,
};

use super::{At, CertificateText, Code, Part, Reader, Spot, Value, kind_of, nearest, within};
use crate::values::MOST_ANSWER_ADDRESSES;

const AS_THE_APP_SAYS: &str =
    "Take it from the app's own settings page or its metadata, as it stands there.";

/// What an app has that uses OpenID Connect, or no sign-in of its own.
pub(crate) const OF_OTHERS: [&str; 11] = [
    "public",
    "redirect_addresses",
    "logout_addresses",
    "pkce_required",
    "groups_in_id_token",
    "profile_in_id_token",
    "offline_access",
    "outlasts_sign_out",
    "tell_sign_out_address",
    "secret",
    "front_check",
];

impl Reader<'_> {
    /// What goes with OpenID Connect only, and stands at an app that uses SAML, is told and read no
    /// further. `fix` says what else could be taken out instead.
    fn not_of_saml(&mut self, whole: &mut Part<'_>, fix: &str) {
        for name in OF_OTHERS {
            if let Some((spot, _)) = whole.left.remove(name) {
                self.fault(
                    spot,
                    &within(&whole.at, name),
                    Code::ValueWrong,
                    "The app uses SAML, and this is for one that uses OpenID Connect.",
                    format!("Leave it out, or {fix} if the app does not use SAML."),
                );
            }
        }
    }

    /// The table of this app, if it has one. `by_template` says that the template that it names connects
    /// it by SAML, with a table or without one.
    pub(super) fn saml(
        &mut self,
        app: &str,
        whole: &mut Part<'_>,
        by_template: bool,
    ) -> Option<Box<WantedSaml>> {
        let part = self.table(whole, "saml", "apps.*.saml");
        if let Some(part) = &part {
            self.not_of_saml(whole, &format!("take [{}] out", part.at));
        } else if by_template {
            self.not_of_saml(whole, "leave \"template\" out");
        }
        let mut part = part?;
        let naming = self.table(&mut part, "naming", "apps.*.saml.naming");
        let saml = WantedSaml {
            spot: part.spot,
            id: self.saml_uri(&mut part, "id", false),
            addresses: self.answer_addresses(&mut part),
            certificates: self.of_app(&mut part, app),
            checks_requests: self.flag(&mut part, "checks_requests"),
            naming: naming.map(|part| self.naming(part)),
            attributes: self.attributes(&mut part),
            signed: self.word(&mut part, "signed", SamlSigned::ALL, SamlSigned::as_str),
            answers_anyway: self.flag(&mut part, "answers_anyway").map(|flag| flag.is),
            another_account: self
                .flag(&mut part, "another_account")
                .is_some_and(|flag| flag.is),
        };
        self.done(part);
        Some(Box::new(saml))
    }

    fn naming(&mut self, mut part: Part<'_>) -> At<SamlNamingChange> {
        let or_none = |said: At<String>| Some(said.is).filter(|said| !said.is_empty());
        let is = SamlNamingChange {
            format: self.word(
                &mut part,
                "format",
                SamlNameFormat::ALL,
                SamlNameFormat::as_str,
            ),
            from: self.word(&mut part, "from", SamlNameFrom::ALL, SamlNameFrom::as_str),
            within: self.saml_uri(&mut part, "within", true).map(or_none),
            meant_for: self.saml_uri(&mut part, "meant_for", true).map(or_none),
        };
        let spot = part.spot;
        self.done(part);
        At { spot, is }
    }

    /// What an app calls itself or something else by. Only where there can be none is it empty.
    fn saml_uri(&mut self, part: &mut Part<'_>, name: &str, or_none: bool) -> Option<At<String>> {
        self.may(part, name, |reader, at, spot, value| {
            let is = reader.uri(at, spot, value, or_none)?;
            Some(At { spot, is })
        })
    }

    fn uri(&mut self, at: &str, spot: Spot, value: Value<'_>, or_none: bool) -> Option<String> {
        let text = self.text(at, spot, value)?;
        if text.is_empty() && !or_none {
            return self.wrong(spot, at, "This is empty.", AS_THE_APP_SAYS);
        }
        if text.len() > LONGEST_SAML_URI {
            let detail = format!("This is longer than {LONGEST_SAML_URI} bytes.");
            return self.wrong(spot, at, detail, AS_THE_APP_SAYS);
        }
        Some(text.to_owned())
    }

    /// One of the words that there are for something.
    pub(super) fn word<T: Copy>(
        &mut self,
        part: &mut Part<'_>,
        name: &str,
        all: &[T],
        as_str: fn(T) -> &'static str,
    ) -> Option<T> {
        self.may(part, name, |reader, at, spot, value| {
            let text = reader.text(at, spot, value)?;
            let found = all.iter().copied().find(|one| as_str(*one) == text);
            found.or_else(|| {
                let words: Vec<_> = all.iter().map(|one| as_str(*one)).collect();
                reader.wrong(
                    spot,
                    at,
                    "This is none of the words that there are for it.",
                    format!("Give one of these, in quotes: {}.", words.join(", ")),
                )
            })
        })
    }

    /// One of a list, which is a table with these settings and no other. `such_as` is one.
    pub(super) fn item<'a>(
        &mut self,
        at: &str,
        spot: Spot,
        value: Value<'a>,
        settings: [&str; 2],
        such_as: &str,
    ) -> Option<Part<'a>> {
        let Some(table) = value.get_ref().as_table() else {
            let detail = format!(
                "This is {}, and it has to be a table.",
                kind_of(value.get_ref())
            );
            return self.wrong(spot, at, detail, format!("Give it as {such_as}."));
        };
        let mut part = self.part(table, "", at.to_owned(), spot);
        let others: Vec<_> = part.left.keys().copied().collect();
        for name in others.into_iter().filter(|name| !settings.contains(name)) {
            let Some((spot, _)) = part.left.remove(name) else {
                continue;
            };
            let meant = nearest(name, &settings);
            let meant = meant.map(|meant| format!("You probably meant \"{meant}\". "));
            self.fault(
                spot,
                &within(at, name),
                Code::SettingUnknown,
                "There is no such setting, so it would do nothing.",
                format!("{}Give it as {such_as}.", meant.unwrap_or_default()),
            );
        }
        Some(part)
    }

    /// Says that a table has to have this.
    pub(super) fn lacks(&mut self, part: &Part<'_>, name: &str, such_as: &str) {
        self.fault(
            part.spot,
            &within(&part.at, name),
            Code::SettingMissing,
            "This has to be there.",
            format!("Give it as {such_as}."),
        );
    }

    fn answer_addresses(&mut self, part: &mut Part<'_>) -> Option<At<Vec<SamlAddress>>> {
        const SUCH_AS: &str = "{ address = \"https://wiki.example.com/saml\" }";
        self.may(part, "addresses", |reader, at, spot, value| {
            let all = reader.each(at, spot, value, |reader, at, spot, value| {
                let settings = ["address", "number"];
                let mut part = reader.item(at, spot, value, settings, SUCH_AS)?;
                if !part.left.contains_key("address") {
                    reader.lacks(&part, "address", SUCH_AS);
                }
                let number = reader.may(&mut part, "number", |reader, at, spot, value| {
                    let number = value.get_ref().as_integer();
                    let number = number.filter(|number| number.radix() == 10);
                    let number = number.and_then(|number| number.as_str().parse().ok());
                    number.or_else(|| {
                        reader.wrong(
                            spot,
                            at,
                            "This has to be a whole number from 0 to 65535.",
                            "Give the \"index\" that the app's metadata has for the address, or leave it out.",
                        )
                    })
                });
                let address = reader.saml_uri(&mut part, "address", false)?;
                Some(SamlAddress {
                    address: address.is,
                    number,
                })
            })?;
            if all.is_empty() {
                let detail = "There is no address, so the app would never be answered.";
                return reader.wrong(spot, at, detail, AS_THE_APP_SAYS);
            }
            if all.len() > MOST_ANSWER_ADDRESSES {
                let detail = format!(
                    "There are {} of these, and at most {MOST_ANSWER_ADDRESSES} are taken.",
                    all.len()
                );
                return reader.wrong(spot, at, detail, "Leave out those that the app no longer uses.");
            }
            reader.not_twice(at, &all, |one| one.address.clone())?;
            let is = all.into_iter().map(|one| one.is).collect();
            Some(At { spot, is })
        })
    }

    fn attributes(&mut self, part: &mut Part<'_>) -> Option<At<Vec<SamlAttribute>>> {
        const SUCH_AS: &str = "{ name = \"email\", from = \"address\" }";
        self.may(part, "attributes", |reader, at, spot, value| {
            let all = reader.each(at, spot, value, |reader, at, spot, value| {
                let mut part = reader.item(at, spot, value, ["name", "from"], SUCH_AS)?;
                for name in ["name", "from"] {
                    if !part.left.contains_key(name) {
                        reader.lacks(&part, name, SUCH_AS);
                    }
                }
                let name = reader.may(&mut part, "name", |reader, at, spot, value| {
                    reader.text(at, spot, value).map(str::to_owned)
                });
                let from = reader.word(&mut part, "from", SamlSource::ALL, SamlSource::as_str);
                Some(SamlAttribute {
                    name: name?,
                    from: from?,
                })
            })?;
            if all.len() > MOST_SAML_ATTRIBUTES {
                let detail = format!(
                    "There are {} of these, and at most {MOST_SAML_ATTRIBUTES} are taken.",
                    all.len()
                );
                return reader.wrong(
                    spot,
                    at,
                    detail,
                    "Leave out those that the app does not use.",
                );
            }
            reader.not_twice(at, &all, |one| one.name.clone())?;
            let is = all.into_iter().map(|one| one.is).collect();
            Some(At { spot, is })
        })
    }

    /// Their texts are kept beside, for whoever can read them.
    fn of_app(&mut self, part: &mut Part<'_>, app: &str) -> Option<At<Vec<SamlCertificate>>> {
        let (spot, all) = self.certificates(part, app, "the app")?;
        self.certificates.extend(all);
        Some(At {
            spot,
            is: Vec::new(),
        })
    }

    /// Those of something, and `signs` with their keys.
    pub(super) fn certificates(
        &mut self,
        part: &mut Part<'_>,
        of: &str,
        signs: &str,
    ) -> Option<(Spot, Vec<CertificateText>)> {
        self.may(part, "certificates", |reader, at, spot, value| {
            let all = reader.each(at, spot, value, |reader, at, spot, value| {
                let text = reader.text(at, spot, value)?;
                if text.contains("PRIVATE KEY") {
                    reader.fault(
                        spot,
                        at,
                        Code::SecretInFile,
                        "A private key stands here, and a file is read by others and kept for long.",
                        format!("Take it out, and give the certificate alone, which is public. If anyone else has seen this file, make a new key at {signs}."),
                    );
                    return None;
                }
                if !text.contains("-----BEGIN CERTIFICATE-----") {
                    return reader.wrong(
                        spot,
                        at,
                        "This is no certificate in PEM.",
                        "Give the certificate itself, in three quotes before and after, with its first and its last line. A fingerprint is not enough in a file.",
                    );
                }
                Some(text.to_owned())
            })?;
            reader.not_twice(at, &all, |text| text.trim().to_owned())?;
            let each = all.into_iter().enumerate();
            let each = each.map(|(number, one)| CertificateText {
                at: format!("{at}[{number}]"),
                spot: one.spot,
                of: of.to_owned(),
                text: one.is,
            });
            Some((spot, each.collect()))
        })
    }
}
