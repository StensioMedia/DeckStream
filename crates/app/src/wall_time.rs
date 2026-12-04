//! Lokal väggtid för klockan och loggarna. UTC används om lokal offset saknas.
use std::time::{SystemTime, UNIX_EPOCH};
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

fn now() -> (i128, Option<OffsetDateTime>) {
    let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    };
    (nanos, local_at(nanos))
}

fn local_at(nanos: i128) -> Option<OffsetDateTime> {
    let utc = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    let offset = UtcOffset::local_offset_at(utc).unwrap_or(UtcOffset::UTC);
    Some(utc.checked_to_offset(offset).unwrap_or(utc))
}

pub fn clock() -> String {
    now().1.map(clock_at).unwrap_or_else(|| "--:--".into())
}

pub fn timestamp() -> String {
    let (nanos, local) = now();
    local
        .map(timestamp_at)
        .unwrap_or_else(|| format!("unix-ns:{nanos}"))
}

fn clock_at(time: OffsetDateTime) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

fn timestamp_at(time: OffsetDateTime) -> String {
    time.format(&Rfc3339)
        .unwrap_or_else(|_| format!("unix:{}", time.unix_timestamp()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::UtcOffset;

    #[test]
    fn preserves_local_offset_nanoseconds_and_date_boundaries()
    -> Result<(), Box<dyn std::error::Error>> {
        let instant = OffsetDateTime::UNIX_EPOCH.replace_nanosecond(123_456_789)?;
        let east = instant.to_offset(UtcOffset::from_hms(1, 0, 0)?);
        let west = instant.to_offset(UtcOffset::from_hms(-5, -30, 0)?);
        assert_eq!(clock_at(east), "01:00");
        assert_eq!(clock_at(west), "18:30");
        assert_eq!(timestamp_at(east), "1970-01-01T01:00:00.123456789+01:00");
        assert_eq!(timestamp_at(west), "1969-12-31T18:30:00.123456789-05:30");
        Ok(())
    }

    #[test]
    fn unrepresentable_rfc3339_offset_keeps_the_actual_unix_time()
    -> Result<(), time::error::ComponentRange> {
        let time = OffsetDateTime::UNIX_EPOCH.to_offset(UtcOffset::from_hms(0, 0, 30)?);
        assert_eq!(timestamp_at(time), "unix:0");
        Ok(())
    }

    #[test]
    fn out_of_range_system_time_is_rejected_without_panicking() {
        assert!(local_at(i128::MAX).is_none());
        assert!(local_at(i128::MIN).is_none());
    }
}
