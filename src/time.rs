//! Dates and times as AIXM writes them: instants are milliseconds since 1970-01-01 UTC (as
//! `f64`, exact well beyond any date a message holds), on the proleptic Gregorian calendar (day
//! counts by Howard Hinnant's `days_from_civil` and `civil_from_days`,
//! <https://howardhinnant.github.io/date_algorithms.html>). Ported from RustGIS's `time` and `date`
//! modules.

/// The years an instant may fall in: far past any data, small enough that day counts can't
/// overflow.
const MAX_YEAR: i64 = 1_000_000;
const DAY_MS: f64 = 86_400_000.0;
#[cfg(test)]
const HOUR_MS: f64 = 3_600_000.0;

/// Reads a text date or date and time: `YYYY`, `YYYY-MM`, `YYYY-MM-DD` (or with `/`), then
/// optionally `T` or a space and `HH:MM[:SS[.fff]]`, then `Z` or an offset (`+05:30`).
pub fn parse_text(s: &str) -> Option<f64> {
    let s = s.trim();
    let (date, time) = match s.find(['T', 't', ' ']) {
        Some(i) => (s.get(..i)?, Some(s.get(i + 1..)?.trim()).filter(|t| !t.is_empty())?),
        None => (s, ""),
    };
    let neg = date.starts_with('-');
    let mut parts = date.trim_start_matches('-').split(['-', '/']);
    let y = digits(parts.next()?, 4, 6)?;
    let y = if neg { -y } else { y };
    let m = parts.next().map(|p| digits(p, 1, 2)).unwrap_or(Some(1))?;
    let d = parts.next().map(|p| digits(p, 1, 2)).unwrap_or(Some(1))?;
    if parts.next().is_some() || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) || y.abs() > MAX_YEAR {
        return None;
    }
    let mut c = Civil::date(y, m, d);
    let mut offset_min = 0i64;
    if !time.is_empty() {
        // Split off the zone: `Z`, or a sign after the clock.
        let (clock, zone) = match time.find(['Z', 'z', '+']).or_else(|| time.get(1..).and_then(|r| r.find('-')).map(|i| i + 1)) {
            Some(i) => (time.get(..i)?, time.get(i..)?),
            None => (time, ""),
        };
        let mut hms = clock.trim().split(':');
        c.hour = digits(hms.next()?, 1, 2)?;
        c.minute = hms.next().map(|p| digits(p, 1, 2)).unwrap_or(Some(0))?;
        c.second = match hms.next() {
            // Up to 60.999: a leap second is accepted on purpose (it reads as the next minute's
            // start).
            // Digits only (`05`, `05.250`): not a sign, an exponent or `inf`.
            Some(p) => {
                let (whole, frac) = p.split_once('.').unwrap_or((p, "0"));
                digits(whole, 1, 2)?;
                if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                p.parse::<f64>().ok().filter(|x| (0.0..61.0).contains(x))?
            }
            None => 0.0,
        };
        if hms.next().is_some() || c.hour > 24 || (c.hour == 24 && (c.minute != 0 || c.second != 0.0)) || c.minute > 59 {
            return None;
        }
        let zone = zone.trim();
        if !(zone.is_empty() || zone.eq_ignore_ascii_case("z")) {
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let z = zone.get(1..)?.replace(':', "");
            let (hh, mm) = (digits(z.get(..2)?, 2, 2)?, z.get(2..).filter(|r| !r.is_empty()).map(|r| digits(r, 2, 2)).unwrap_or(Some(0))?);
            // An offset is at most 23:59 (real ones are within ±14:00): `+99:99` isn't one.
            if hh > 23 || mm > 59 {
                return None;
            }
            offset_min = sign * (hh * 60 + mm);
        }
    }
    Some(c.ms() - offset_min as f64 * 60_000.0)
}

/// A run of `min` to `max` ASCII digits as a number.
fn digits(s: &str, min: usize, max: usize) -> Option<i64> {
    (s.len() >= min && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten()
}

/// Formats an instant with tokens `YYYY`, `YY`, `MMMM` (January), `MMM` (Jan), `MM`, `M`, `DD`,
/// `D`, `HH`, `H`, `mm`, `ss`; other characters are kept, and so is text in brackets (`[Day] D`).
pub fn format(t: f64, fmt: &str) -> String {
    if !t.is_finite() {
        return String::new();
    }
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let c = Civil::of(t);
    let month = MONTHS.get((c.month - 1).clamp(0, 11) as usize).copied().unwrap_or("");
    let tokens: [(&str, String); 12] = [
        ("YYYY", format!("{:04}", c.year)),
        ("YY", format!("{:02}", c.year.rem_euclid(100))),
        ("MMMM", month.to_string()),
        ("MMM", month.chars().take(3).collect()),
        ("MM", format!("{:02}", c.month)),
        ("M", c.month.to_string()),
        ("DD", format!("{:02}", c.day)),
        ("D", c.day.to_string()),
        ("HH", format!("{:02}", c.hour)),
        ("H", c.hour.to_string()),
        ("mm", format!("{:02}", c.minute)),
        ("ss", format!("{:02}", c.second.floor() as i64)),
    ];
    let mut out = String::new();
    let mut rest = fmt;
    'outer: while !rest.is_empty() {
        // `[text]` is kept as it is (`YYYY-MM-DD[T]HH`).
        if let Some(r) = rest.strip_prefix('[')
            && let Some(end) = r.find(']')
        {
            out.push_str(r.get(..end).unwrap_or(""));
            rest = r.get(end + 1..).unwrap_or("");
            continue;
        }
        for (tok, val) in &tokens {
            if let Some(r) = rest.strip_prefix(tok) {
                out.push_str(val);
                rest = r;
                continue 'outer;
            }
        }
        let mut ch = rest.chars();
        out.extend(ch.next());
        rest = ch.as_str();
    }
    out
}

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// The days in a month (1 to 12) of the proleptic Gregorian calendar; 31 for another month.
fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date; the arithmetic saturates instead of
/// overflowing.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year.saturating_sub(1) } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = month.saturating_add(9) % 12;
    let doy = ((153 * mp + 2) / 5).saturating_add(day).saturating_sub(1);
    let doe = (yoe * 365 + yoe / 4 - yoe / 100).saturating_add(doy);
    era.saturating_mul(146_097).saturating_add(doe).saturating_sub(719_468)
}

/// The proleptic Gregorian date `days` after 1970-01-01 as `(year, month, day)`.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

struct Civil {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: f64,
}

impl Civil {
    fn date(year: i64, month: i64, day: i64) -> Civil {
        Civil { year, month, day, hour: 0, minute: 0, second: 0.0 }
    }

    fn of(t: f64) -> Civil {
        let t = t.clamp(-1e17, 1e17);
        let days = (t / DAY_MS).floor();
        let ms = t - days * DAY_MS;
        let (year, month, day) = civil_from_days(days as i64);
        let secs = ms / 1000.0;
        let hour = (secs / 3600.0).floor() as i64;
        let minute = ((secs - hour as f64 * 3600.0) / 60.0).floor() as i64;
        Civil { year, month, day, hour, minute, second: secs - hour as f64 * 3600.0 - minute as f64 * 60.0 }
    }

    fn ms(&self) -> f64 {
        let days = days_from_civil(self.year, self.month, self.day);
        days as f64 * DAY_MS + (self.hour * 3600 + self.minute * 60) as f64 * 1000.0 + self.second * 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> f64 {
        parse_text(s).unwrap_or(f64::NAN)
    }

    #[test]
    fn reads_text_dates() {
        assert_eq!(d("1970-01-01"), 0.0);
        assert_eq!(d("1970-01-02T00:00:00Z"), DAY_MS);
        assert_eq!(d("2015-03-01"), 1_425_168_000_000.0);
        assert_eq!(d("2015/3/1"), d("2015-03-01"));
        assert_eq!(d("2015-03"), d("2015-03-01"));
        assert_eq!(d("2015"), d("2015-01-01"));
        assert_eq!(d("2015-03-01 12:30"), d("2015-03-01") + 12.5 * HOUR_MS);
        assert_eq!(d("2015-03-01T12:00:00+02:00"), d("2015-03-01") + 10.0 * HOUR_MS);
        assert_eq!(d("2015-03-01T12:00:00-0130"), d("2015-03-01") + 13.5 * HOUR_MS);
        assert_eq!(d("2015-03-01T00:00:00.500Z"), d("2015-03-01") + 500.0);
        assert_eq!(d("2015-03-01T24:00"), d("2015-03-02"));
        for bad in [
            "",
            "x",
            "2015-13-01",
            "2015-02-30",
            "2015-02-01T25:00",
            "2015-02-01T24:30",
            "12",
            "2015-01-01-01",
            "\u{3a9}",
            "2015-01-01T",
            "99999999999-01-01",
            "2015-01-01T00:00+99:99",
            "2015-01-01T00:00:1e1",
            "2015-01-01T00:00:+5",
            "2015-01-01T00:00:5.",
            "2015-01-01T00:00:inf",
        ] {
            assert!(parse_text(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn formats_dates() {
        let t = d("2023-08-05T09:07:03Z");
        assert_eq!(format(t, "YYYY-MM-DD HH:mm:ss"), "2023-08-05 09:07:03");
        assert_eq!(format(t, "MMM D, YYYY"), "Aug 5, 2023");
        assert_eq!(format(t, "MMMM YY"), "August 23");
        assert_eq!(format(t, "YYYY-MM-DD[T]HH [Day] D"), "2023-08-05T09 Day 5");
        assert_eq!(format(f64::NAN, "YYYY"), "");
    }
}
