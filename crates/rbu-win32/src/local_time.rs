//! Local calendar dates without the `time/local-offset` dependency.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use time::{Date, Month, OffsetDateTime};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx};

const WINDOWS_TO_UNIX_EPOCH_SECONDS: i64 = 11_644_473_600;
const TICKS_PER_SECOND: i64 = 10_000_000;
const UNIX_EPOCH_FILETIME_TICKS: i64 = WINDOWS_TO_UNIX_EPOCH_SECONDS * TICKS_PER_SECOND;

/// Today's local calendar date, falling back to UTC only if Windows returns an
/// invalid calendar value.
pub fn local_today() -> Date {
    // SAFETY: GetLocalTime takes no caller-owned pointers and returns a fully
    // initialized SYSTEMTIME value by value.
    let local = unsafe { GetLocalTime() };
    date_from_system_time(local).unwrap_or_else(|| OffsetDateTime::now_utc().date())
}

/// Convert a Windows `FILETIME` tick count to its local calendar date.
///
/// Pre-epoch and future timestamps are rejected before the timezone conversion;
/// `SystemTimeToTzSpecificLocalTimeEx` applies the active zone's historical DST
/// rules for the supplied instant.
pub fn local_date_from_filetime(ticks: i64) -> Option<Date> {
    if ticks <= UNIX_EPOCH_FILETIME_TICKS || ticks > now_filetime_ticks()? {
        return None;
    }

    let filetime = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks as u64 >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    // SAFETY: `filetime` and `utc` are live, properly aligned stack values;
    // FileTimeToSystemTime writes only to `utc` and its result is checked.
    unsafe { FileTimeToSystemTime(&filetime, &mut utc).ok()? };

    let mut local = SYSTEMTIME::default();
    // SAFETY: `utc` and `local` are valid for the call; a null timezone pointer
    // selects the current dynamic zone so historical DST rules apply, and the
    // result is checked.
    unsafe { SystemTimeToTzSpecificLocalTimeEx(None, &utc, &mut local).ok()? };
    date_from_system_time(local)
}

/// Convert a standard-library timestamp to its local calendar date.
pub fn local_date_from_system_time(instant: SystemTime) -> Option<Date> {
    let since_epoch = instant.duration_since(UNIX_EPOCH).ok()?;
    local_date_from_filetime(duration_to_filetime_ticks(since_epoch)?)
}

fn now_filetime_ticks() -> Option<i64> {
    duration_to_filetime_ticks(SystemTime::now().duration_since(UNIX_EPOCH).ok()?)
}

fn duration_to_filetime_ticks(duration: Duration) -> Option<i64> {
    let seconds = i64::try_from(duration.as_secs()).ok()?;
    seconds
        .checked_mul(TICKS_PER_SECOND)?
        .checked_add(i64::from(duration.subsec_nanos() / 100))?
        .checked_add(UNIX_EPOCH_FILETIME_TICKS)
}

fn date_from_system_time(stamp: SYSTEMTIME) -> Option<Date> {
    let month = u8::try_from(stamp.wMonth)
        .ok()
        .and_then(|month| Month::try_from(month).ok())?;
    Date::from_calendar_date(
        i32::from(stamp.wYear),
        month,
        u8::try_from(stamp.wDay).ok()?,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn stamp(year: u16, month: u16, day: u16) -> SYSTEMTIME {
        SYSTEMTIME {
            wYear: year,
            wMonth: month,
            wDay: day,
            ..SYSTEMTIME::default()
        }
    }

    #[test]
    fn calendar_conversion_rejects_invalid_dates() {
        assert!(date_from_system_time(stamp(2023, 2, 29)).is_none());
        assert!(date_from_system_time(stamp(2024, 2, 29)).is_some());
        assert!(date_from_system_time(stamp(2024, 13, 1)).is_none());
    }

    #[test]
    fn filetime_conversion_rejects_pre_epoch_and_future_values() {
        assert!(local_date_from_filetime(0).is_none());
        assert!(local_date_from_filetime(UNIX_EPOCH_FILETIME_TICKS).is_none());
        assert!(local_date_from_filetime(UNIX_EPOCH_FILETIME_TICKS - 1).is_none());
        assert!(local_date_from_filetime(i64::MAX).is_none());
    }

    #[test]
    fn current_time_converts_to_a_local_date() {
        assert!(local_date_from_system_time(SystemTime::now()).is_some());
        assert!(local_date_from_system_time(UNIX_EPOCH - Duration::from_secs(1)).is_none());
    }
}
