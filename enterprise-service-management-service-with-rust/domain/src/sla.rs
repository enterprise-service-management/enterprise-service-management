//! Response and resolution targets over a business calendar (spec §6.6).

use std::collections::BTreeSet;

use jiff::{
    SignedDuration, Timestamp, ToSpan,
    civil::{Date, Weekday},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};

/// Working hours, Monday to Friday, in one time zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calendar {
    /// IANA zone name.
    pub time_zone: String,
    /// First working hour, 0 to 23.
    pub start_hour: i8,
    /// Hour work stops, 1 to 23, after `start_hour`.
    pub end_hour: i8,
    /// Local dates excluded from working hours.
    #[serde(default)]
    pub holidays: BTreeSet<Date>,
}

impl Calendar {
    fn works_on(&self, date: Date) -> bool {
        !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
            && !self.holidays.contains(&date)
    }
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
    add_work(
        from,
        SignedDuration::from_mins(i64::from(minutes)),
        calendar,
    )
}

/// Move an outstanding deadline by the exact working time spent waiting.
/// The policy limit applies to the target alone.
///
/// # Errors
///
/// For invalid working hours, time zone or dates outside the supported range.
pub fn postpone(
    deadline: Timestamp,
    since: Timestamp,
    until: Timestamp,
    calendar: Option<&Calendar>,
) -> Result<Timestamp, String> {
    if deadline <= since || until <= since {
        return Ok(deadline);
    }
    let delay = working_time(since, until, calendar)?;
    if delay.is_zero() {
        return Ok(deadline);
    }
    add_work(deadline, delay, calendar)
}

fn add_work(
    from: Timestamp,
    mut left: SignedDuration,
    calendar: Option<&Calendar>,
) -> Result<Timestamp, String> {
    let Some(cal) = calendar else {
        return from.checked_add(left).map_err(|e| e.to_string());
    };
    let zone = zone_of(cal)?;
    let mut date = from.to_zoned_datetime(zone.clone()).date();
    // Each iteration advances a day, up to the last representable date.
    loop {
        if cal.works_on(date) {
            let (start, close) = hours(date, cal, &zone)?;
            let open = start.max(from);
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
}

/// The whole minutes of working time between `from` and `to`, at most [`MAX_MINUTES`]. With no
/// calendar, clock time.
///
/// # Errors
///
/// For an unknown zone, hours that are not a working day, or a date out of range.
pub fn elapsed(from: Timestamp, to: Timestamp, calendar: Option<&Calendar>) -> Result<u32, String> {
    let duration = working_time(from, to, calendar)?;
    Ok(u32::try_from(duration.as_mins())
        .unwrap_or(MAX_MINUTES)
        .min(MAX_MINUTES))
}

fn working_time(
    from: Timestamp,
    to: Timestamp,
    calendar: Option<&Calendar>,
) -> Result<SignedDuration, String> {
    if to <= from {
        return Ok(SignedDuration::ZERO);
    }
    let Some(cal) = calendar else {
        return Ok(to.duration_since(from));
    };
    let zone = zone_of(cal)?;
    let mut date = from.to_zoned_datetime(zone.clone()).date();
    let mut total = SignedDuration::ZERO;
    loop {
        let (open, close) = hours(date, cal, &zone)?;
        if cal.works_on(date) {
            let worked = close.min(to).duration_since(open.max(from));
            if worked.is_positive() {
                total += worked;
            }
        }
        if close >= to {
            break;
        }
        date = date.checked_add(1.day()).map_err(|e| e.to_string())?;
    }
    Ok(total)
}

/// The calendar's zone, once its hours are known to be a working day.
fn zone_of(cal: &Calendar) -> Result<TimeZone, String> {
    if !(0..24).contains(&cal.start_hour)
        || !(1..24).contains(&cal.end_hour)
        || cal.start_hour >= cal.end_hour
    {
        return Err("working hours must start before they end, within one day".into());
    }
    TimeZone::get(&cal.time_zone).map_err(|e| e.to_string())
}

/// When work starts and stops on `date`.
fn hours(date: Date, cal: &Calendar, zone: &TimeZone) -> Result<(Timestamp, Timestamp), String> {
    let at = |hour: i8| {
        date.at(hour, 0, 0, 0)
            .to_zoned_datetime(zone.clone())
            .map(|z| z.timestamp())
            .map_err(|e| e.to_string())
    };
    Ok((at(cal.start_hour)?, at(cal.end_hour)?))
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
            holidays: BTreeSet::new(),
        }
    }

    #[test]
    fn carries_over_a_weekend() {
        // Friday 16:00 GMT plus two working hours is Monday 10:00.
        let got = due(t("2027-01-08T16:00:00Z"), 120, Some(&london())).unwrap();
        assert_eq!(got, t("2027-01-11T10:00:00Z"));
    }

    #[test]
    fn holidays_use_local_dates_for_deadlines_and_waits() {
        let mut cal = london();
        cal.time_zone = "Pacific/Auckland".into();
        cal.holidays.insert("2027-01-11".parse().unwrap());
        let from = t("2027-01-08T03:00:00Z"); // Friday 16:00 NZDT
        let by = t("2027-01-11T21:00:00Z"); // Tuesday 10:00 NZDT
        assert_eq!(due(from, 120, Some(&cal)).unwrap(), by);
        assert_eq!(elapsed(from, by, Some(&cal)).unwrap(), 120);
        let mut value = serde_json::to_value(&cal).unwrap();
        assert_eq!(value["holidays"][0], "2027-01-11");
        value["holidays"][0] = "2027-02-30".into();
        assert!(serde_json::from_value::<Calendar>(value.clone()).is_err());
        value.as_object_mut().unwrap().remove("holidays");
        assert!(
            serde_json::from_value::<Calendar>(value)
                .unwrap()
                .holidays
                .is_empty()
        );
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
    fn counts_only_working_time() {
        // Friday 16:00 to Monday 10:00 is two working hours, the inverse of `due`.
        let (from, to) = (t("2027-01-08T16:00:00Z"), t("2027-01-11T10:00:00Z"));
        assert_eq!(elapsed(from, to, Some(&london())).unwrap(), 120);
        assert_eq!(elapsed(to, from, Some(&london())).unwrap(), 0);
        // A weekend alone is nothing; with no calendar it is all counted.
        let (sat, sun) = (t("2027-01-09T09:00:00Z"), t("2027-01-10T09:00:00Z"));
        assert_eq!(elapsed(sat, sun, Some(&london())).unwrap(), 0);
        assert_eq!(elapsed(sat, sun, None).unwrap(), 1440);
        assert_eq!(
            elapsed(from, t("2099-01-01T00:00:00Z"), Some(&london())).unwrap(),
            MAX_MINUTES
        );
    }

    #[test]
    fn waits_keep_fractional_minutes_and_do_not_revive_expired_targets() {
        let start = t("2027-01-08T16:59:40.5Z");
        let end = t("2027-01-11T09:00:10Z");
        let target = t("2027-01-08T17:00:00Z");
        assert_eq!(
            postpone(target, start, end, Some(&london())).unwrap(),
            t("2027-01-11T09:00:29.5Z")
        );
        assert_eq!(postpone(start, start, end, None).unwrap(), start);
        assert_eq!(
            postpone(target, start, t("2029-01-08T16:59:40.5Z"), None).unwrap(),
            t("2029-01-08T17:00:00Z")
        );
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
