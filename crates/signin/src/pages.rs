//! What each page shows. The words are in `templates/`.

use askama::Template;
use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse, Response};
use hallkeep_core::Home;

use crate::assets;
use crate::problem::{Problem, protect};
use crate::setup::Fields;
use crate::site::Here;

/// What every page has.
pub struct Frame {
    /// The version in the addresses of the styles and the script.
    pub assets: &'static str,
    pub issuer: String,
    /// The place, as the person knows it.
    pub place: String,
    /// Goes back with everything the page sends.
    pub form: String,
    /// The page's button was pressed while its script was not there. It says so.
    pub script_lost: bool,
}

impl Frame {
    pub fn of(here: &Here) -> Self {
        Self {
            assets: assets::version(),
            issuer: here.site.issuer.clone(),
            place: here.site.title.clone(),
            form: here.form_token(),
            script_lost: false,
        }
    }

    /// For the page that answers [`Lost`](crate::steps::Lost).
    pub fn without_script(here: &Here) -> Self {
        Self {
            script_lost: true,
            ..Self::of(here)
        }
    }
}

pub fn show(page: &impl Template) -> Result<Response, Problem> {
    let page = page.render().map_err(Problem::failed)?;
    Ok(Html(page).into_response())
}

#[derive(Template)]
#[template(path = "setup.html")]
pub struct SetupPage {
    pub frame: Frame,
    pub link: String,
    pub typed: Fields,
}

#[derive(Template)]
#[template(path = "recover.html")]
pub struct RecoverPage {
    pub frame: Frame,
    pub link: String,
    pub name: String,
}

#[derive(Template)]
#[template(path = "sign_in.html")]
pub struct SignInPage {
    pub frame: Frame,
    /// The title of the app they are on their way to.
    pub app: Option<String>,
    pub request: Option<String>,
    pub through: Option<String>,
    pub signed_out: bool,
}

#[derive(Template)]
#[template(path = "passkey.html")]
pub struct PasskeyPage {
    pub frame: Frame,
    /// As it was typed, if it was.
    pub name: String,
}

#[derive(Template)]
#[template(path = "apps.html")]
pub struct AppsPage {
    pub frame: Frame,
    pub home: Home,
}

#[derive(Template)]
#[template(path = "no_access.html")]
pub struct NoAccessPage {
    pub frame: Frame,
    pub name: String,
    pub app: String,
    pub why: NoAccess,
    pub request: String,
    pub reference: String,
}

/// Asks through which of their organizations someone opens an app. Whoever sends people to apps has
/// it drawn here, so that it looks like the rest.
#[derive(Template)]
#[template(path = "choose.html")]
pub struct ChoosePage {
    pub assets: &'static str,
    /// The app's title.
    pub app: String,
    /// The title of each organization, and where choosing it leads.
    pub choices: Vec<(String, String)>,
}

impl ChoosePage {
    pub fn answer(app: String, choices: Vec<(String, String)>) -> Response {
        let assets = assets::version();
        let page = show(&Self {
            assets,
            app,
            choices,
        });
        match page {
            Ok(mut page) => {
                protect(page.headers_mut());
                page
            }
            Err(problem) => problem.answer(&HeaderMap::new()),
        }
    }
}

/// What a person is told of [`hallkeep_core::Reason`]. Theirs to know is what to do, and not which
/// organization has or does not have them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoAccess {
    NotGiven,
    AppOff,
    AnotherProof,
}

impl AppsPage {
    fn title(&self) -> String {
        const WORDS: [&str; 13] = [
            "No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten",
            "Eleven", "Twelve",
        ];
        let count = self.home.apps.len();
        let number = WORDS
            .get(count)
            .map_or_else(|| count.to_string(), |word| (*word).to_owned());
        match count {
            0 => "No apps are open to you yet".to_owned(),
            1 => format!("{number} app is open to you"),
            _ => format!("{number} apps are open to you"),
        }
    }

    /// Such as "owner of Northwind Dental and member of Southwind Dental".
    fn places(&self) -> String {
        let places = self.home.places.iter();
        let places: Vec<_> = places
            .map(|place| format!("{} of {}", place.role.as_str(), place.organization))
            .collect();
        match places.split_last() {
            Some((last, [])) => last.clone(),
            Some((last, before)) => format!("{} and {last}", before.join(", ")),
            None => String::new(),
        }
    }
}

/// The letter on an app's tile.
fn letter(title: &str) -> String {
    let first = title.chars().find(|letter| letter.is_alphanumeric());
    first.map_or_else(String::new, |letter| letter.to_uppercase().collect())
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{HomeApp, HomePlace, Role};

    use super::*;

    fn page(apps: usize, places: &[(&str, Role)]) -> AppsPage {
        let place = |(organization, role): &(&str, Role)| HomePlace {
            organization: (*organization).to_owned(),
            role: *role,
        };
        let app = HomeApp {
            title: "Wiki".to_owned(),
            launch_address: None,
        };
        AppsPage {
            frame: Frame {
                assets: "",
                issuer: String::new(),
                place: String::new(),
                form: String::new(),
                script_lost: false,
            },
            home: Home {
                name: "Robin".to_owned(),
                places: places.iter().map(place).collect(),
                apps: vec![app; apps],
            },
        }
    }

    /// Browsers send a form that says nothing else in the address, where logs keep it.
    #[test]
    fn a_form_that_needs_the_script_posts_to_its_own_page_without_it() {
        let templates = std::fs::read_dir("templates").unwrap();
        let mut found = 0;
        for template in templates {
            let path = template.unwrap().path();
            let page = std::fs::read_to_string(&path).unwrap();
            for form in page.split("<form").skip(1) {
                let (form, _) = form.split_once("</form>").unwrap();
                let (tag, inside) = form.split_once('>').unwrap();
                if !tag.contains("data-passkey=") {
                    continue;
                }
                found += 1;
                let of = |name: &str| {
                    let (_, value) = tag.split_once(&format!("{name}=\""))?;
                    value.split_once('"').map(|(value, _)| value)
                };
                assert_eq!(of("method"), Some("post"), "{path:?}");
                assert_eq!(of("action"), of("data-steps"), "{path:?}");
                let token = r#"<input type="hidden" name="form" value="{{ frame.form }}">"#;
                assert!(inside.contains(token), "{path:?}");
                // Which says what went wrong.
                let trouble = r#"{% include "trouble.html" %}"#;
                assert!(inside.contains(trouble), "{path:?}");
            }
        }
        assert_eq!(found, 6);
    }

    #[test]
    fn the_apps_are_counted_in_words() {
        for (count, title) in [
            (0, "No apps are open to you yet"),
            (1, "One app is open to you"),
            (2, "Two apps are open to you"),
            (12, "Twelve apps are open to you"),
            (13, "13 apps are open to you"),
        ] {
            assert_eq!(page(count, &[]).title(), title);
        }
    }

    #[test]
    fn places_read_as_a_sentence() {
        let (a, b, c) = (("A", Role::Owner), ("B", Role::Member), ("C", Role::Admin));
        for (places, sentence) in [
            (&[][..], ""),
            (&[a], "owner of A"),
            (&[a, b], "owner of A and member of B"),
            (&[a, b, c], "owner of A, member of B and admin of C"),
        ] {
            assert_eq!(page(0, places).places(), sentence);
        }
    }

    #[test]
    fn a_tile_has_the_first_letter_there_is() {
        for (title, shown) in [("wiki", "W"), ("(new) CRM", "N"), ("東京", "東"), ("!", "")] {
            assert_eq!(letter(title), shown);
        }
    }
}
