//! Wall-clock helpers. The firmware feeds in a Unix timestamp (SNTP);
//! everything here is pure.

use chrono::{DateTime, Datelike, FixedOffset, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use display_core::{clock::ClockTime, sky::SkyTime, LocalTime};

/// Unix ms before which the clock is considered unsynced (2024-01-01):
/// the ESP32 has no RTC and boots at the epoch until SNTP answers.
pub const MIN_VALID_UNIX_MS: i64 = 1_704_067_200_000;

#[must_use]
pub fn is_synced(unix_ms: i64) -> bool {
    unix_ms >= MIN_VALID_UNIX_MS
}

/// `2026-11-29T16:01:02.345Z`, the format the dash writes.
#[must_use]
pub fn rfc3339_ms(unix_ms: i64) -> String {
    Utc.timestamp_millis_opt(unix_ms)
        .single()
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Parse a Postgres `timestamptz` as rendered by PostgREST (RFC 3339)
/// or in Postgres' text format (`2026-01-02 03:04:05.123456+00`), as
/// Realtime sends it.
#[must_use]
pub fn parse_timestamp(s: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(s)
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f%#z"))
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%#z"))
        .ok()
}

/// Same instant? Unparseable values compare by string.
#[must_use]
pub fn same_instant(a: &str, b: &str) -> bool {
    match (parse_timestamp(a), parse_timestamp(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

/// Broken-down local time at `unix_ms` in IANA zone `tz` (UTC when
/// missing or unknown: the ESP32 has no system zone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millis: u16,
}

#[must_use]
pub fn local(unix_ms: i64, tz: Option<&str>) -> Local {
    let utc = Utc.timestamp_millis_opt(unix_ms).single().unwrap_or_default();
    match tz.filter(|s| !s.is_empty()).and_then(|s| s.parse::<Tz>().ok()) {
        Some(zone) => broken_down(&utc.with_timezone(&zone)),
        None => broken_down(&utc),
    }
}

fn broken_down<T: Datelike + Timelike>(t: &T) -> Local {
    Local {
        year: t.year(),
        month: t.month() as u8,
        day: t.day() as u8,
        hour: t.hour() as u8,
        minute: t.minute() as u8,
        // Leap-second representations can push these past 59/999.
        second: t.second().min(59) as u8,
        millis: (t.nanosecond() / 1_000_000).min(999) as u16,
    }
}

impl Local {
    #[must_use]
    pub fn clock(&self) -> ClockTime {
        ClockTime {
            hour: self.hour,
            minute: self.minute,
            second: self.second,
        }
    }

    #[must_use]
    pub fn local_time(&self) -> LocalTime {
        LocalTime {
            hour: self.hour,
            minute: self.minute,
            second: self.second,
            millis: self.millis,
        }
    }

    #[must_use]
    pub fn sky(&self) -> SkyTime {
        SkyTime {
            year: self.year,
            month: self.month,
            day: self.day,
            hour: self.hour,
            minute: self.minute,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-11-29T16:01:02.345Z
    const T: i64 = 1_795_968_062_345;

    #[test]
    fn formats_like_the_dash() {
        assert_eq!(rfc3339_ms(T), "2026-11-29T16:01:02.345Z");
        assert!(is_synced(T));
        assert!(!is_synced(5_000));
    }

    #[test]
    fn timezones() {
        let utc = local(T, None);
        assert_eq!((utc.hour, utc.minute, utc.second, utc.millis), (16, 1, 2, 345));
        let la = local(T, Some("America/Los_Angeles"));
        assert_eq!(la.hour, 8);
        let tokyo = local(T, Some("Asia/Tokyo"));
        assert_eq!((tokyo.day, tokyo.hour), (30, 1));
        // Unknown zone falls back to UTC.
        assert_eq!(local(T, Some("Mars/Olympus")), utc);
        assert_eq!(utc.sky().year, 2026);
    }

    #[test]
    fn timestamp_formats_compare_as_instants() {
        assert!(same_instant(
            "2026-11-28T10:00:00.123456+00:00",
            "2026-11-28 10:00:00.123456+00"
        ));
        assert!(same_instant("2026-11-28T10:00:00Z", "2026-11-28T02:00:00-08:00"));
        assert!(!same_instant("2026-11-28T10:00:00Z", "2026-11-28T10:00:01Z"));
        assert!(same_instant("garbage", "garbage"));
        assert!(!same_instant("garbage", "2026-11-28T10:00:01Z"));
    }
}
