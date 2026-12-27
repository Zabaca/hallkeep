//! Days and times on the pages. The server does not know where somebody is, so it writes them by the clock of
//! Greenwich, and `times.js` puts the reader's own in their place, as the console shows them. A letter is read
//! anywhere and stays as it is.

use std::fmt;

use askama::filters::HtmlSafe;
use hallkeep_core::day_and_time;
use time::macros::format_description;
use time::{OffsetDateTime, UtcOffset};

/// Written as a `time` element. A page with one has `times.html` in its head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct When {
    at: OffsetDateTime,
    has_time: bool,
}

/// Such as "25 December 2026".
pub fn day(at: &OffsetDateTime) -> When {
    When {
        at: at.to_offset(UtcOffset::UTC),
        has_time: false,
    }
}

/// Such as "25 December 2026 at 09:30 UTC".
pub fn moment(at: &OffsetDateTime) -> When {
    When {
        has_time: true,
        ..day(at)
    }
}

impl fmt::Display for When {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let form = format_description!("[year]-[month]-[day]T[hour]:[minute]Z");
        let exact = self.at.format(form).map_err(|_| fmt::Error)?;
        if self.has_time {
            let words = day_and_time(self.at);
            return write!(
                f,
                "<time datetime=\"{exact}\" data-to=\"minute\">{words}</time>"
            );
        }
        let (day, month, year) = (self.at.day(), self.at.month(), self.at.year());
        write!(f, "<time datetime=\"{exact}\">{day} {month} {year}</time>")
    }
}

/// It is made of numbers and the names of months.
impl HtmlSafe for When {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_reads_as_people_write_it() {
        let at = OffsetDateTime::UNIX_EPOCH;
        let first = "<time datetime=\"1970-01-01T00:00Z\">1 January 1970</time>";
        assert_eq!(day(&at).to_string(), first);
        let west = UtcOffset::from_hms(-9, 0, 0).unwrap();
        assert_eq!(day(&at.to_offset(west)).to_string(), first);
        assert_eq!(
            moment(&at.to_offset(west)).to_string(),
            "<time datetime=\"1970-01-01T00:00Z\" data-to=\"minute\">1 January 1970 at 00:00 UTC</time>"
        );
    }
}
