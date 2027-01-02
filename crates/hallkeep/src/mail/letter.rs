//! A letter as mail: the same words as plain text and as simple HTML. There is no picture in it and
//! nothing that tells anybody when it is read.

use askama::Template;
use hallkeep_core::{Mail, MailServer, cut_title, mail_address};
use hallkeep_look::colour::{Shades, accent_for};
use lettre::message::header::{HeaderName, HeaderValue};
use lettre::message::{Mailbox, MultiPart};
use lettre::{Address, Message};
use uuid::Uuid;

#[derive(Template)]
#[template(path = "letter.html")]
struct Html<'a> {
    subject: &'a str,
    /// Whose it is, at the top.
    title: Option<String>,
    /// Their colour with what is written on it, by the sums of the pages.
    shades: Option<Shades>,
    paragraphs: Vec<&'a str>,
    code: Option<&'a str>,
    link: Option<&'a (String, String)>,
}

/// So many characters of a title stand at the top of a letter.
const AT_THE_TOP: usize = 80;

fn html<'a>(mail: &'a Mail, subject: &'a str) -> Html<'a> {
    let look = mail.look.as_ref();
    let colour = look.and_then(|look| look.colour.as_deref());
    Html {
        subject,
        title: title_of(mail),
        shades: colour.and_then(|colour| accent_for(colour).ok()),
        paragraphs: mail.text.split("\n\n").collect(),
        code: mail.code.as_deref(),
        link: mail.link.as_ref(),
    }
}

fn title_of(mail: &Mail) -> Option<String> {
    let title = mail.look.as_ref().and_then(|look| look.title.as_deref());
    title.map(|title| cut_title(title, AT_THE_TOP).replace(char::is_control, " "))
}

/// None when one of its addresses is none.
pub fn write(server: &MailServer, mail: &Mail) -> Option<Message> {
    let sender: Address = mail_address(&server.sender).ok()?.parse().ok()?;
    let to: Address = mail_address(&mail.to).ok()?.parse().ok()?;
    // Names that people chose are in it, and the end of a line would begin something else.
    let one_line = |text: &str| text.replace(char::is_control, " ");
    let subject = one_line(&mail.subject);
    let html = html(mail, &subject);
    // Its number would otherwise end in what this machine is called.
    let number = format!("<{}@{}>", Uuid::now_v7(), sender.domain());
    let name = one_line(&server.sender_name);
    let auto = HeaderName::new_from_ascii_str("Auto-Submitted");
    Message::builder()
        .message_id(Some(number))
        .from(Mailbox::new(Some(name), sender))
        .to(Mailbox::new(None, to))
        .subject(subject.as_str())
        // So that nobody's absence is answered with a letter.
        .raw_header(HeaderValue::new(auto, "auto-generated".to_owned()))
        .multipart(MultiPart::alternative_plain_html(
            plain(mail),
            html.render().ok()?,
        ))
        .ok()
}

fn plain(mail: &Mail) -> String {
    let title = title_of(mail).map(|title| format!("{title}\n\n"));
    let mut text = title.unwrap_or_default() + &mail.text;
    if let Some(code) = &mail.code {
        text.push_str(&format!("\n\n    {code}"));
    }
    if let Some((says, address)) = &mail.link {
        text.push_str(&format!("\n\n{says}:\n{address}"));
    }
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{LetterLook, MailSecurity};

    use super::*;

    fn server() -> MailServer {
        MailServer {
            host: "smtp.example.com".to_owned(),
            port: 465,
            security: MailSecurity::Tls,
            login: None,
            sender: "login@example.com".to_owned(),
            sender_name: "Northwind Dental".to_owned(),
        }
    }

    fn mail() -> Mail {
        Mail {
            to: "robin@example.com".to_owned(),
            subject: "Join Northwind Dental".to_owned(),
            text: "Sam invites you.\n\nIt works until Friday.".to_owned(),
            code: Some("123456".to_owned()),
            link: Some((
                "Join".to_owned(),
                "https://login.example.com/invitation/abc".to_owned(),
            )),
            good_until: None,
            look: None,
        }
    }

    /// What is taken where an address comes in is one that a letter can go to.
    #[test]
    fn every_address_that_is_kept_can_get_a_letter() {
        let mut taken = 0;
        for letter in (0..=127_u8).map(char::from) {
            for around in [
                "robin#@example.com",
                "#@example.com",
                "robin@a#b.example",
                "robin@#.example",
                "robin@#a.example",
                "robin@a#.example",
            ] {
                let typed = around.replace('#', &letter.to_string());
                if let Ok(kept) = mail_address(&typed) {
                    assert!(kept.parse::<Address>().is_ok(), "{kept:?}");
                    taken += 1;
                }
            }
        }
        assert!(taken > 300, "{taken}");
    }

    #[test]
    fn both_parts_say_the_same_and_load_nothing() {
        let plain = plain(&mail());
        assert_eq!(
            plain,
            "Sam invites you.\n\nIt works until Friday.\n\n    123456\n\nJoin:\nhttps://login.example.com/invitation/abc\n"
        );
        let mail = mail();
        let html = html(&mail, &mail.subject).render().unwrap();
        for part in ["Sam invites you.", "It works until Friday.", "123456"] {
            assert!(html.contains(part), "{part}");
        }
        assert!(html.contains(r#"href="https://login.example.com/invitation/abc""#));
        for loads in ["src=", "<img", "<link", "<script", "url("] {
            assert!(!html.contains(loads), "{loads}");
        }
    }

    /// Ticket 43: a title and a colour, which are read by whatever pair the pages have, in light and in dark,
    /// and still nothing that is loaded.
    #[test]
    fn a_letter_of_an_organization_has_its_title_and_colour_and_loads_nothing() {
        let looking = |colour: &str| Mail {
            look: Some(LetterLook {
                title: Some("Northwind <b>Dental</b>".to_owned()),
                colour: Some(colour.to_owned()),
            }),
            ..mail()
        };
        let dressed = looking("#ffee00");
        let shades = accent_for("#ffee00").unwrap();
        let shown = html(&dressed, &dressed.subject).render().unwrap();
        let pair = format!("background:{};color:{}", shades.accent, shades.on_accent);
        // At the top and on the button.
        assert_eq!(shown.matches(&pair).count(), 2, "{shown}");
        assert!(shown.contains("Northwind &#60;b&#62;Dental"), "{shown}");
        assert!(shown.contains("prefers-color-scheme: dark"), "{shown}");
        // The address is read as it is, under the button.
        assert!(shown.contains("<br>https://login.example.com/invitation/abc<"));
        for loads in ["src=", "<img", "<link", "<script", "url(", "@import"] {
            assert!(!shown.contains(loads), "{loads}");
        }
        let said = plain(&dressed);
        assert!(
            said.starts_with("Northwind <b>Dental</b>\n\nSam invites you."),
            "{said}"
        );
        // A colour that is none paints nothing, and a long title is cut.
        let odd = looking("red;}body{display:none");
        let shown = html(&odd, &odd.subject).render().unwrap();
        assert!(!shown.contains("display:none"), "{shown}");
        let long = Mail {
            look: Some(LetterLook {
                title: Some("N".repeat(200)),
                colour: None,
            }),
            ..mail()
        };
        let top = format!("{}...\n\n", "N".repeat(80));
        assert!(plain(&long).starts_with(&top), "{}", plain(&long));
        // A name without a space is as wide as it is long, in a sentence and on the button too.
        let shown = html(&long, &long.subject).render().unwrap();
        let (_, all) = shown.split_once("<body").unwrap();
        let (_, outer) = all.split_once("<div style=\"").unwrap();
        let outer = outer.split('"').next().unwrap();
        assert!(outer.contains("overflow-wrap:anywhere"), "{outer}");
    }

    /// An organization's title and a person's name are in letters, and add nothing to them.
    #[test]
    fn what_people_wrote_stays_text() {
        let evil = Mail {
            subject: "Join a\r\nBcc: sam@example.com\r\n\r\n<b>".to_owned(),
            text: "<a href=\"https://evil.example.com\">Join</a>".to_owned(),
            ..mail()
        };
        let named = MailServer {
            sender_name: "a\r\nBcc: sam@example.com\" <x@example.com>".to_owned(),
            ..server()
        };
        let message = write(&named, &evil).unwrap();
        let to: Vec<_> = message
            .envelope()
            .to()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(to, ["robin@example.com"]);
        let sent = String::from_utf8(message.formatted()).unwrap();
        let sent = sent.replace("=\r\n", "");
        let (head, body) = sent.split_once("\r\n\r\n").unwrap();
        assert!(!head.contains("\r\nBcc"), "{head}");
        assert!(!body.contains("<a href=3D\"https://evil"), "{body}");
        assert!(body.contains("&#60;a href=3D&#34;https://evil"), "{body}");
        for wrong in ["robin", "robin@example.com\r\nRCPT TO:<a@example.com>", ""] {
            let wrong = Mail {
                to: wrong.to_owned(),
                ..mail()
            };
            assert!(write(&server(), &wrong).is_none());
        }
    }

    #[test]
    fn a_letter_says_nothing_of_the_machine_and_asks_for_no_answer() {
        let sent = String::from_utf8(write(&server(), &mail()).unwrap().formatted()).unwrap();
        assert!(
            sent.contains("\r\nAuto-Submitted: auto-generated\r\n"),
            "{sent}"
        );
        let number = sent.lines().find(|line| line.starts_with("Message-ID:"));
        assert!(number.unwrap().ends_with("@example.com>"), "{sent}");
    }
}
