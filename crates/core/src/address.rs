use url::Host;

const LONGEST: usize = 254;
const LONGEST_NAME: usize = 64;

/// Why something is not the address of a mailbox, for whoever wrote it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoAddress {
    #[error("This is not an email address.")]
    Malformed,
    #[error("This is longer than {LONGEST} characters.")]
    TooLong,
    /// The letter, and the plain one that it is taken for.
    #[error("The \"{0}\" in this is a letter of another alphabet that looks like \"{1}\".")]
    LooksLike(char, char),
    #[error(
        "This has \"{0}\" before the @, where Hallkeep takes only plain letters, digits and signs."
    )]
    Foreign(char),
    #[error("This has a character before the @ that cannot be seen (U+{:04X}).", u32::from(*.0))]
    Unseen(char),
}

impl NoAddress {
    pub fn fix(self) -> String {
        match self {
            Self::Malformed | Self::TooLong => {
                "Give one address and nothing else, such as robin@example.com.".to_owned()
            }
            Self::LooksLike(_, plain) => {
                format!("Type it anew with \"{plain}\". With the other letter it is another mailbox.")
            }
            Self::Foreign(_) => {
                "Give an address of that person in the letters a to z. What is after the @ can be in any alphabet.".to_owned()
            }
            Self::Unseen(_) => "Type the address anew, and do not paste it.".to_owned(),
        }
    }
}

/// An email address as Hallkeep keeps, compares and shows it: in plain letters, so that none looks like
/// another. A domain in another alphabet is written as the internet's own servers know it (`xn--`), and two
/// ways to type one are the same. Whether there is such a mailbox, and whose it is, only a letter can show.
pub fn mail_address(sent: &str) -> Result<String, NoAddress> {
    let (name, at) = sent.split_once('@').ok_or(NoAddress::Malformed)?;
    if let Some(letter) = name.chars().find(|letter| !letter.is_ascii()) {
        return Err(match looks_like(letter) {
            Some(plain) => NoAddress::LooksLike(letter, plain),
            None if is_unseen(letter) || letter.is_control() => NoAddress::Unseen(letter),
            None => NoAddress::Foreign(letter),
        });
    }
    let is_plain = |letter: char| {
        letter.is_ascii_alphanumeric()
            || letter.is_ascii_punctuation() && !"\"(),:;<>@[\\]".contains(letter)
    };
    let fits = (1..=LONGEST_NAME).contains(&name.len())
        && name.chars().all(is_plain)
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains("..");
    if !fits {
        return Err(NoAddress::Malformed);
    }
    let address = format!("{name}@{}", plain_domain(at).ok_or(NoAddress::Malformed)?);
    if address.len() > LONGEST {
        return Err(NoAddress::TooLong);
    }
    Ok(address)
}

/// A part of an address that somebody looks for, as it stands in one. What is no part of any stays as it is.
pub fn plain_part(typed: &str) -> String {
    let plain = match typed.rsplit_once('@') {
        Some((name, at)) => plain_domain(at).map(|at| format!("{name}@{at}")),
        None => plain_domain(typed),
    };
    plain.unwrap_or_else(|| typed.to_owned())
}

fn plain_domain(sent: &str) -> Option<String> {
    // What is written as a number in an address of a website is nothing here.
    if sent.contains('%') {
        return None;
    }
    let Ok(Host::Domain(domain)) = Host::parse(sent) else {
        return None;
    };
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || letter == '-';
    let fits = |part: &str| {
        (1..=63).contains(&part.len())
            && part.chars().all(is_plain)
            && !part.starts_with('-')
            && !part.ends_with('-')
    };
    domain.split('.').all(fits).then_some(domain)
}

/// Letters of other alphabets, and the plain ones that most typefaces draw like them. One that is missing here
/// is refused all the same, and only said in other words.
const ALIKE: [(&str, &str); 4] = [
    ("асԁеһіјӏкорԛѕѵԝхуѡ", "acdehijlkopqsvwxyw"),
    ("АВСЕНІЈКМОРԚЅТѴԜХУ", "ABCEHIJKMOPQSTVWXY"),
    ("αγικνορυχωΑΒΕΖΗΙΚΜΝΟΡΤΥΧ", "ayikvopuxwABEZHIKMNOPTYX"),
    ("ɑɡıſ", "agif"),
];

/// The plain letter that one of another alphabet is taken for.
pub fn looks_like(letter: char) -> Option<char> {
    // Plain ones that are as wide as a Chinese letter.
    if let wide @ '\u{ff01}'..='\u{ff5e}' = letter {
        return char::from_u32(u32::from(wide) - 0xfee0);
    }
    ALIKE.iter().find_map(|(others, plain)| {
        let mut pairs = others.chars().zip(plain.chars());
        pairs
            .find(|(other, _)| *other == letter)
            .map(|(_, plain)| plain)
    })
}

/// What takes room at most and shows nothing: spaces, and what Unicode says a reader may pass over
/// (`Default_Ignorable_Code_Point`), with the empty braille pattern.
pub fn is_unseen(letter: char) -> bool {
    letter.is_whitespace()
        || matches!(letter,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// The mailbox that an address is of, as far as anybody can see from outside. Many addresses lead to one: what follows
/// a `+` is for its owner to sort by, and Google takes no notice of dots.
pub fn mailbox(address: &str) -> String {
    let address = address.to_lowercase();
    let (name, domain) = address.rsplit_once('@').unwrap_or((&address, ""));
    let name = name.split_once('+').map_or(name, |(name, _)| name);
    match domain {
        "gmail.com" | "googlemail.com" => format!("{}@gmail.com", name.replace('.', "")),
        _ => format!("{name}@{domain}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_can_go_to_an_address() {
        for good in [
            "robin@example.com",
            "robin.vega+home@mail.example.com",
            "o'neil@example.com",
            "ro_bin@xn--bcher-kva.example",
            "Robin@example.com",
            "robin@localhost",
            &format!("{}@example.com", "a".repeat(64)),
        ] {
            assert_eq!(mail_address(good), Ok(good.to_owned()));
        }
        for bad in [
            "",
            "robin",
            "@example.com",
            "robin@",
            "robin@a@b.example",
            "robin vega@example.com",
            "Robin <robin@example.com>",
            "robin@example.com,other@example.com",
            "robin@example.com\r\nBcc: other@example.com",
            "robin@example.com\0",
            "robin\0@example.com",
            ".robin@example.com",
            "robin.@example.com",
            "robin..vega@example.com",
            "robin@127.0.0.1",
            "robin@[::1]",
            "robin@example.com.",
            "robin@.example.com",
            "robin@example..com",
            "robin@exa,mple.com",
            "robin@%65xample.com",
            "robin@xn--a.example",
            "robin@-a.example",
            "robin@a-.example",
            "robin@my_host.example",
            &format!("robin@{}.example", "a".repeat(64)),
            &format!("{}@example.com", "a".repeat(65)),
        ] {
            assert_eq!(mail_address(bad), Err(NoAddress::Malformed), "{bad:?}");
        }
    }

    /// The length counts as it is kept, where a domain of another alphabet is longer than it looks.
    #[test]
    fn an_address_has_a_length() {
        let long = |last: usize| format!("robin@{}{}", "a.".repeat(100), "b".repeat(last));
        assert_eq!(mail_address(&long(48)), Ok(long(48)));
        assert_eq!(mail_address(&long(49)), Err(NoAddress::TooLong));
        let other = format!("robin@{}\u{fc}", "a.".repeat(121));
        assert_eq!(other.chars().count(), 249);
        assert_eq!(mail_address(&other), Err(NoAddress::TooLong));
    }

    #[test]
    fn a_domain_is_written_in_plain_letters_however_it_is_typed() {
        for (typed, kept) in [
            ("sam@\u{435}xample.com", "sam@xn--xample-2of.com"),
            ("robin@m\u{fc}ller.example", "robin@xn--mller-kva.example"),
            ("robin@mu\u{308}ller.example", "robin@xn--mller-kva.example"),
            ("robin@M\u{dc}LLER.Example", "robin@xn--mller-kva.example"),
            ("robin@xn--mller-kva.example", "robin@xn--mller-kva.example"),
            ("robin@XN--MLLER-KVA.example", "robin@xn--mller-kva.example"),
            ("Robin@Example.COM", "Robin@example.com"),
            // As wide as Chinese letters, its full stop too, and with what cannot be seen.
            ("robin@\u{ff45}xample\u{3002}com", "robin@example.com"),
            ("robin@exam\u{200b}ple.com", "robin@example.com"),
        ] {
            assert_eq!(mail_address(typed).as_deref(), Ok(kept), "{typed:?}");
            assert_eq!(mail_address(kept).as_deref(), Ok(kept));
        }
    }

    #[test]
    fn a_part_of_an_address_is_looked_for_as_it_is_kept() {
        for (typed, kept) in [
            ("m\u{fc}ller.example", "xn--mller-kva.example"),
            ("M\u{dc}LLER", "xn--mller-kva"),
            ("@m\u{fc}ller.example", "@xn--mller-kva.example"),
            ("bin@m\u{fc}ller", "bin@xn--mller-kva"),
            ("robin", "robin"),
            ("robin@", "robin@"),
            ("robin@example.", "robin@example."),
        ] {
            assert_eq!(plain_part(typed), kept);
        }
    }

    #[test]
    fn a_letter_of_another_alphabet_is_named_where_only_plain_ones_are_taken() {
        for (typed, why) in [
            (
                "s\u{430}m@example.com",
                NoAddress::LooksLike('\u{430}', 'a'),
            ),
            (
                "r\u{3bf}bin@example.com",
                NoAddress::LooksLike('\u{3bf}', 'o'),
            ),
            (
                "\u{ff52}obin@example.com",
                NoAddress::LooksLike('\u{ff52}', 'r'),
            ),
            (
                "rob\u{131}n@example.com",
                NoAddress::LooksLike('\u{131}', 'i'),
            ),
            ("ren\u{e9}@example.com", NoAddress::Foreign('\u{e9}')),
            ("ro\u{200b}bin@example.com", NoAddress::Unseen('\u{200b}')),
            ("ro\u{85}bin@example.com", NoAddress::Unseen('\u{85}')),
            ("ro\u{3164}bin@example.com", NoAddress::Unseen('\u{3164}')),
        ] {
            assert_eq!(mail_address(typed), Err(why), "{typed:?}");
            let said = format!("{why} {}", why.fix());
            assert!(!said.chars().any(is_unseen_but_a_space), "{said:?}");
        }
        assert_eq!(
            NoAddress::LooksLike('\u{430}', 'a').to_string(),
            "The \"\u{430}\" in this is a letter of another alphabet that looks like \"a\"."
        );
        assert_eq!(
            NoAddress::Unseen('\u{200b}').to_string(),
            "This has a character before the @ that cannot be seen (U+200B)."
        );
    }

    fn is_unseen_but_a_space(letter: char) -> bool {
        letter != ' ' && is_unseen(letter)
    }

    #[test]
    fn many_spellings_of_one_mailbox_are_one() {
        for (address, is_of) in [
            ("robin@example.com", "robin@example.com"),
            ("Robin+notes@Example.com", "robin@example.com"),
            ("robin+a+b@example.com", "robin@example.com"),
            ("r.o.b.i.n+x@gmail.com", "robin@gmail.com"),
            ("ro.bin@googlemail.com", "robin@gmail.com"),
            // Elsewhere these are two people.
            ("ro.bin@example.com", "ro.bin@example.com"),
            ("+robin@example.com", "@example.com"),
        ] {
            assert_eq!(mailbox(address), is_of, "{address}");
        }
    }

    /// Each stands beside its plain one, so one too many or too few would name a wrong letter.
    #[test]
    fn letters_that_look_alike_stand_in_pairs() {
        for (others, plain) in ALIKE {
            assert_eq!(others.chars().count(), plain.len(), "{plain}");
            assert!(others.chars().all(|letter| !letter.is_ascii()), "{others}");
            assert!(plain.bytes().all(|letter| letter.is_ascii_alphabetic()));
        }
        assert_eq!(looks_like('\u{425}'), Some('X'));
        assert_eq!(looks_like('\u{ff5e}'), Some('~'));
        assert_eq!(looks_like('\u{ff5f}'), None);
    }

    proptest::proptest! {
        /// Whatever is typed, what is kept is plain, and is kept as it is when it is typed again.
        #[test]
        fn what_is_kept_is_plain(name in "[a-zA-Z.+]{1,8}", at in "\\PC{1,12}(\\.\\PC{1,4})?") {
            if let Ok(kept) = mail_address(&format!("{name}@{at}")) {
                proptest::prop_assert!(kept.bytes().all(|byte| byte.is_ascii_graphic()));
                proptest::prop_assert_eq!(mail_address(&kept), Ok(kept));
            }
        }
    }
}
