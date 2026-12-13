//! Hybrid Logical Clock (plan-v3 §3.1):
//! `YYYY-MM-DDTHH:MM:SS.ffffffZ-CCCC-<device_id>`, lexicographically sortable.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use time::format_description::FormatItem;
use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime};

use crate::{Error, Result};

const TS_LEN: usize = 27; // 2026-12-12T00:00:00.000000Z

const TS_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:6]Z");

fn parse_ts(s: &str) -> Option<i64> {
    PrimitiveDateTime::parse(s, TS_FORMAT)
        .ok()
        .map(|dt| dt.assume_utc().unix_timestamp_nanos() as i64 / 1_000)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Hlc(String);

impl Hlc {
    pub fn new(timestamp_micros: i64, counter: u32, device_id: &str) -> Result<Self> {
        if device_id.is_empty() || !device_id.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::InvalidHlc(format!("bad device id: {device_id}")));
        }
        let dt = OffsetDateTime::from_unix_timestamp_nanos(i128::from(timestamp_micros) * 1_000)
            .map_err(|e| Error::InvalidHlc(e.to_string()))?;
        let ts = dt
            .format(TS_FORMAT)
            .map_err(|e| Error::InvalidHlc(e.to_string()))?;
        Ok(Self(format!("{ts}-{counter:04X}-{device_id}")))
    }

    pub fn parse(s: &str) -> Result<Self> {
        if s.len() < TS_LEN + 1 + 4 + 1 + 1 {
            return Err(Error::InvalidHlc(s.to_string()));
        }
        let ts = &s[..TS_LEN];
        parse_ts(ts).ok_or_else(|| Error::InvalidHlc(s.to_string()))?;
        let rest = &s[TS_LEN..];
        let rest = rest
            .strip_prefix('-')
            .ok_or_else(|| Error::InvalidHlc(s.to_string()))?;
        let (counter, device) = rest
            .split_once('-')
            .ok_or_else(|| Error::InvalidHlc(s.to_string()))?;
        u32::from_str_radix(counter, 16).map_err(|_| Error::InvalidHlc(s.to_string()))?;
        if device.is_empty() {
            return Err(Error::InvalidHlc(s.to_string()));
        }
        Ok(Self(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn timestamp_micros(&self) -> i64 {
        debug_assert!(self.0.len() >= TS_LEN);
        parse_ts(&self.0[..TS_LEN]).unwrap_or(0)
    }

    pub fn counter(&self) -> u32 {
        let rest = &self.0[TS_LEN + 1..];
        let (counter, _) = rest.split_once('-').unwrap_or(("0", ""));
        u32::from_str_radix(counter, 16).unwrap_or(0)
    }

    pub fn device_id(&self) -> &str {
        let rest = &self.0[TS_LEN + 1..];
        let (_, device) = rest.split_once('-').unwrap_or(("0", ""));
        device
    }
}

impl std::fmt::Display for Hlc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::str::FromStr for Hlc {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

/// Monotonic HLC generator for one device.
#[derive(Debug)]
pub struct HlcClock {
    device_id: String,
    last: Option<Hlc>,
}

impl HlcClock {
    pub fn new(device_id: impl Into<String>, last: Option<Hlc>) -> Self {
        Self {
            device_id: device_id.into(),
            last,
        }
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn last(&self) -> Option<&Hlc> {
        self.last.as_ref()
    }

    /// Next HLC, strictly greater than the previous one even if the wall clock
    /// goes backwards or stays within the same microsecond.
    pub fn tick(&mut self) -> Result<Hlc> {
        self.tick_at(now_micros())
    }

    pub fn tick_at(&mut self, wall_micros: i64) -> Result<Hlc> {
        let (ts, counter) = match &self.last {
            None => (wall_micros, 0),
            Some(last) => {
                if wall_micros > last.timestamp_micros() {
                    (wall_micros, 0)
                } else if last.counter() < u32::MAX {
                    (last.timestamp_micros(), last.counter() + 1)
                } else {
                    (last.timestamp_micros().saturating_add(1), 0)
                }
            }
        };
        let hlc = Hlc::new(ts, counter, &self.device_id)?;
        self.last = Some(hlc.clone());
        Ok(hlc)
    }
}

pub fn now_micros() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_parse_roundtrip() {
        let hlc = Hlc::new(1_766_000_000_000_000, 7, "dev-1").unwrap();
        assert_eq!(&hlc.as_str()[..TS_LEN], "2025-12-17T19:33:20.000000Z");
        assert!(hlc.as_str().ends_with("-0007-dev-1"));
        let parsed = Hlc::parse(hlc.as_str()).unwrap();
        assert_eq!(parsed, hlc);
        assert_eq!(parsed.counter(), 7);
        assert_eq!(parsed.device_id(), "dev-1");
        assert_eq!(parsed.timestamp_micros(), 1_766_000_000_000_000);
    }

    #[test]
    fn rejects_garbage() {
        assert!(Hlc::parse("nope").is_err());
        assert!(Hlc::parse("2026-12-12T00:00:00.000000Z-0001-").is_err());
    }

    #[test]
    fn clock_is_monotonic_with_same_or_slower_wall_clock() {
        let mut clock = HlcClock::new("dev", None);
        let a = clock.tick_at(1_000_000).unwrap();
        let b = clock.tick_at(1_000_000).unwrap();
        let c = clock.tick_at(999_000).unwrap();
        let d = clock.tick_at(2_000_000).unwrap();
        assert!(a < b);
        assert!(
            b < c,
            "wall clock moving backwards must not break monotonicity"
        );
        assert!(c < d);
    }

    #[test]
    fn lexicographic_order_matches_generation_order() {
        let mut clock = HlcClock::new("aaaaaaaa", None);
        let mut prev = None;
        for i in 0..1_000u32 {
            let now = 1_766_000_000_000_000 + i64::from(i % 7);
            let hlc = clock.tick_at(now).unwrap();
            if let Some(p) = &prev {
                assert!(p < &hlc);
            }
            prev = Some(hlc);
        }
    }
}
