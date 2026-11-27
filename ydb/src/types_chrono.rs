//! Chrono conversions for [`crate::Value`] (feature `chrono`).
//!
//! YDB datetime values are stored as [`std::time::SystemTime`] in [`Value`].
//! These impls map common `chrono` types through that representation.

use crate::errors::YdbError;
use crate::types::Value;
use crate::YdbResult;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use std::time::SystemTime;

/// Which [`Value`] datetime variant to use when encoding chrono types.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChronoValueKind {
    /// Second granularity (`Value::DateTime`).
    DateTime,
    /// Microsecond granularity (`Value::Timestamp`).
    #[default]
    Timestamp,
    /// Wide signed datetime (`Value::Datetime64`).
    Datetime64,
}

impl ChronoValueKind {
    pub(crate) fn encode_system_time(self, t: SystemTime) -> Value {
        match self {
            Self::DateTime => Value::DateTime(t),
            Self::Timestamp => Value::Timestamp(t),
            Self::Datetime64 => Value::Datetime64(t),
        }
    }

    pub(crate) fn matches_value(self, value: &Value) -> bool {
        matches!(
            (self, value),
            (Self::DateTime, Value::DateTime(_))
                | (Self::Timestamp, Value::Timestamp(_))
                | (Self::Datetime64, Value::Datetime64(_))
                | (
                    Self::Timestamp,
                    Value::DateTime(_) | Value::Datetime64(_) | Value::Timestamp64(_)
                )
                | (
                    Self::DateTime,
                    Value::Timestamp(_) | Value::Datetime64(_) | Value::Timestamp64(_)
                )
                | (
                    Self::Datetime64,
                    Value::DateTime(_) | Value::Timestamp(_) | Value::Timestamp64(_)
                )
        )
    }
}

fn system_time_from_datetime(dt: DateTime<Utc>) -> SystemTime {
    SystemTime::from(dt)
}

fn system_time_from_naive_datetime(dt: NaiveDateTime) -> SystemTime {
    system_time_from_datetime(DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc))
}

fn system_time_from_naive_date(date: NaiveDate) -> YdbResult<SystemTime> {
    let midnight = date
        .and_hms_opt(0, 0, 0)
        .ok_or_else(|| YdbError::Convert("invalid naive date".to_string()))?;
    Ok(system_time_from_naive_datetime(midnight))
}

impl From<DateTime<Utc>> for Value {
    fn from(value: DateTime<Utc>) -> Self {
        Value::Timestamp(system_time_from_datetime(value))
    }
}

impl TryFrom<Value> for DateTime<Utc> {
    type Error = YdbError;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        let st: SystemTime = value.try_into()?;
        Ok(DateTime::<Utc>::from(st))
    }
}

impl From<NaiveDateTime> for Value {
    fn from(value: NaiveDateTime) -> Self {
        Value::Timestamp(system_time_from_naive_datetime(value))
    }
}

impl TryFrom<Value> for NaiveDateTime {
    type Error = YdbError;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        let dt: DateTime<Utc> = value.try_into()?;
        Ok(dt.naive_utc())
    }
}

impl From<NaiveDate> for Value {
    fn from(value: NaiveDate) -> Self {
        Value::Date(
            system_time_from_naive_date(value)
                .expect("midnight from valid NaiveDate is always valid"),
        )
    }
}

impl TryFrom<Value> for NaiveDate {
    type Error = YdbError;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        let st: SystemTime = value.try_into()?;
        let dt = DateTime::<Utc>::from(st);
        Ok(dt.date_naive())
    }
}

/// Encode `DateTime<Utc>` using an explicit [`Value`] datetime variant.
pub fn datetime_to_value(dt: DateTime<Utc>, kind: ChronoValueKind) -> Value {
    kind.encode_system_time(system_time_from_datetime(dt))
}

/// Decode `DateTime<Utc>` from any supported datetime [`Value`].
pub fn value_to_datetime(value: Value) -> YdbResult<DateTime<Utc>> {
    value.try_into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Timelike};
    use std::time::Duration;

    #[test]
    fn roundtrip_utc_timestamp() {
        let dt = Utc.with_ymd_and_hms(2024, 6, 1, 12, 30, 45).unwrap();
        let back: DateTime<Utc> = Value::from(dt).try_into().unwrap();
        assert_eq!(back, dt);
    }

    #[test]
    fn naive_date_maps_to_date() {
        let d = NaiveDate::from_ymd_opt(2024, 6, 1).unwrap();
        let value: Value = d.into();
        assert!(matches!(value, Value::Date(_)));
        let back: NaiveDate = value.try_into().unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn kind_encodes_datetime64() {
        let dt = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        let v = datetime_to_value(dt, ChronoValueKind::Datetime64);
        assert!(matches!(v, Value::Datetime64(_)));
    }

    #[test]
    fn system_time_bridge_matches_std() {
        let dt = Utc.with_ymd_and_hms(2024, 6, 1, 12, 0, 0).unwrap();
        let st = SystemTime::UNIX_EPOCH + Duration::from_secs(dt.timestamp() as u64);
        let parsed: DateTime<Utc> = Value::Timestamp(st).try_into().unwrap();
        assert_eq!(parsed.timestamp(), dt.timestamp());
        assert_eq!(parsed.nanosecond(), dt.nanosecond());
    }
}