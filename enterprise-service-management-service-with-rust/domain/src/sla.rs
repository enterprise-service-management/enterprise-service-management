//! Response and resolution targets over a business calendar (spec §6.6).

use jiff::{SignedDuration, Timestamp, ToSpan, civil::Weekday, tz::TimeZone};
use serde::{Deserialize, Serialize};

/// Working hours, Monday to Friday, in one time zone. Public holidays are not modelled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calendar {
    /// IANA zone name.
    pub time_zone: String,
    /// First working hour, 0 to 23.
    pub start_hour: i8,
    /// Hour work stops, 1 to 23, after `start_hour`.
    pub end_hour: i8,
}

/// The longest target accepted: a year of minutes.
pub const MAX_MINUTES: u32 = 525_600;

/// When `minutes` of working time after `from` have passed. With no calendar, clock time.
///
/// # Errors
///
/// For an unknown zone, hours that are not a working day, or a date out of range.
pub fn due(
    from: Timestamp,
    minutes: u32,
    calendar: Option<&Calendar>,
) -> Result<Timestamp, String> {
    if minutes > MAX_MINUTES {
        return Err("target is too long".into());
    }
    let mut left = SignedDuration::from_mins(i64::from(minutes));
    let Some(cal) = calendar else {
        return from.checked_add(left).map_err(|e| e.to_string());
    };
    if !(0..24).contains(&cal.start_hour)
        || !(1..24).contains(&cal.end_hour)
        || cal.start_hour >= cal.end_hour
    {
        return Err("working hours must start before they end, within one day".into());
    }
    let zone = TimeZone::get(&cal.time_zone).map_err(|e| e.to_string())?;
    let mut date = from.to_zoned(zone.clone()).date();
    // Bounded: the longest target in the shortest working day is far below this.
    for _ in 0..800_000 {
        if !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday) {
            let at = |hour: i8| {
                date.at(hour, 0, 0, 0)
                    .to_zoned(zone.clone())
                    .map(|z| z.timestamp())
                    .map_err(|e| e.to_string())
            };
            let open = at(cal.start_hour)?.max(from);
            let close = at(cal.end_hour)?;
            if open < close {
                let available = close.duration_since(open);
                if left <= available {
                    return open.checked_add(left).map_err(|e| e.to_string());
                }
                left -= available;
            }
        }
        date = date.checked_add(1.day()).map_err(|e| e.to_string())?;
    }
    Err("target does not fit the calendar".into())
}

/// How a running target stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Comfortably inside.
    Within,
    /// Past the warning share of the time, not yet due.
    Warning,
    /// Past due.
    Breached,
}

/// Where a target set at `from` and due at `due` stands at `now`, warning once `warn_percent` of the
/// elapsed clock time has gone.
#[must_use]
pub fn standing(from: Timestamp, due: Timestamp, now: Timestamp, warn_percent: u8) -> Standing {
    if now >= due {
        return Standing::Breached;
    }
    let whole = due.duration_since(from).as_secs();
    let gone = now.duration_since(from).as_secs();
    if whole > 0 && i128::from(gone) * 100 >= i128::from(whole) * i128::from(warn_percent) {
        Standing::Warning
    } else {
        Standing::Within
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn london() -> Calendar {
        Calendar {
            time_zone: "Europe/London".into(),
            start_hour: 9,
            end_hour: 17,
        }
    }

    #[test]
    fn carries_over_a_weekend() {
        // Friday 16:00 GMT plus two working hours is Monday 10:00.
        let got = due(t("2027-01-08T16:00:00Z"), 120, Some(&london())).unwrap();
        assert_eq!(got, t("2027-01-11T10:00:00Z"));
    }

    #[test]
    fn follows_summer_time() {
        // 09:00 in London in July is 08:00 UTC.
        let got = due(t("2027-07-05T02:00:00Z"), 60, Some(&london())).unwrap();
        assert_eq!(got, t("2027-07-05T09:00:00Z"));
    }

    #[test]
    fn clock_time_without_a_calendar_and_bad_calendars_refused() {
        assert_eq!(
            due(t("2027-01-09T00:00:00Z"), 60, None).unwrap(),
            t("2027-01-09T01:00:00Z")
        );
        let mut c = london();
        c.end_hour = 9;
        assert!(due(t("2027-01-09T00:00:00Z"), 1, Some(&c)).is_err());
        c = london();
        c.time_zone = "Mars/Olympus".into();
        assert!(due(t("2027-01-09T00:00:00Z"), 1, Some(&c)).is_err());
    }

    #[test]
    fn warns_then_breaches() {
        let from = t("2027-01-01T00:00:00Z");
        let by = t("2027-01-01T01:40:00Z");
        assert_eq!(
            standing(from, by, t("2027-01-01T01:00:00Z"), 75),
            Standing::Within
        );
        assert_eq!(
            standing(from, by, t("2027-01-01T01:15:00Z"), 75),
            Standing::Warning
        );
        assert_eq!(standing(from, by, by, 75), Standing::Breached);
    }
}
