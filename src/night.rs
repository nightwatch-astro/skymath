// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Observing-night keys: which calendar date does a night of imaging belong to?
//!
//! An observing night runs from **local noon to the next local noon**, and is
//! named after the calendar date on which it *starts*. A frame taken at 01:30
//! on 2026-12-23 therefore belongs to the night of 2026-12-22. There is no
//! split at midnight, so one session is never cut in two.
//!
//! "Local" is supplied by the caller, in one of two ways:
//!
//! - [`observing_night`] takes a [`UtcOffset`]: the civil clock of the site.
//!   skymath carries no time-zone database, so resolve the IANA zone to the
//!   offset in force at the instant (for example with `jiff` or `chrono-tz`)
//!   and pass that. Passing the offset at the *frame's own instant* keeps a
//!   frame's night stable; across a DST change the two nights that meet at the
//!   change are 23 or 25 hours long, which is the civil-noon definition.
//! - [`observing_night_at_longitude`] uses mean solar time of the site
//!   longitude (offset = longitude / 15 hours), for sites with no zone.
//!
//! [`observing_night_bounds`] returns the noon-to-noon interval of a night for
//! a fixed offset; it is always exactly 24 hours long.

use time::{Date, Duration, OffsetDateTime, Time, UtcOffset};

use crate::angle::Angle;
use crate::error::{Error, Result};

/// The observing night (named by its starting local date) that contains `at`,
/// for a site whose civil clock is `utc_offset`.
///
/// Local times from 12:00:00 onward belong to that date's night; earlier times
/// belong to the previous date's night.
///
/// ```
/// use skymath::observing_night;
/// use time::macros::{date, datetime, offset};
///
/// // 01:30 local on the 23rd is still the night of the 22nd.
/// let at = datetime!(2026-12-23 01:30 +01:00);
/// assert_eq!(observing_night(at, offset!(+1)), date!(2026-12-22));
/// // The same instant read in UTC (00:30) is also the night of the 22nd,
/// // but 12:00 local flips to the next night.
/// assert_eq!(observing_night(datetime!(2026-12-23 12:00 +01:00), offset!(+1)), date!(2026-12-23));
/// ```
#[must_use]
pub fn observing_night(at: OffsetDateTime, utc_offset: UtcOffset) -> Date {
    let local = at.to_offset(utc_offset);
    if local.hour() < 12 {
        local.date().previous_day().unwrap_or(local.date())
    } else {
        local.date()
    }
}

/// The observing night containing `at` at a site with no civil time zone:
/// local *mean solar* time, offset = `longitude` / 15 hours (east positive).
///
/// # Errors
/// [`Error::OutOfRange`] when `longitude` is non-finite or outside ±180°.
///
/// ```
/// use skymath::{observing_night_at_longitude, Angle};
/// use time::macros::{date, datetime};
///
/// // 10:30 UTC at 120°E is 18:30 local solar time: the same date's night.
/// let night = observing_night_at_longitude(datetime!(2026-12-23 10:30 UTC), Angle::from_degrees(120.0))?;
/// assert_eq!(night, date!(2026-12-23));
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn observing_night_at_longitude(at: OffsetDateTime, longitude: Angle) -> Result<Date> {
    let lon = longitude.degrees();
    if !lon.is_finite() || lon.abs() > 180.0 {
        return Err(Error::OutOfRange {
            what: "longitude",
            value: lon,
        });
    }
    // ±180° is ±12 h, always inside UtcOffset's range.
    let seconds = (lon / 15.0 * 3600.0).round() as i32;
    let offset = UtcOffset::from_whole_seconds(seconds).map_err(|_| Error::OutOfRange {
        what: "longitude",
        value: lon,
    })?;
    Ok(observing_night(at, offset))
}

/// The half-open noon-to-noon interval `[start, end)` of `night` for a fixed
/// civil offset. `end - start` is exactly 24 hours.
///
/// ```
/// use skymath::observing_night_bounds;
/// use time::macros::{date, datetime, offset};
///
/// let (start, end) = observing_night_bounds(date!(2026-12-22), offset!(+1));
/// assert_eq!(start, datetime!(2026-12-22 12:00 +01:00));
/// assert_eq!(end, datetime!(2026-12-23 12:00 +01:00));
/// ```
#[must_use]
pub fn observing_night_bounds(
    night: Date,
    utc_offset: UtcOffset,
) -> (OffsetDateTime, OffsetDateTime) {
    let noon = Time::from_hms(12, 0, 0).expect("12:00:00 is a valid time");
    let start = night.with_time(noon).assume_offset(utc_offset);
    (start, start + Duration::days(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::{date, datetime, offset};

    #[test]
    fn midnight_does_not_split_a_night() {
        let o = offset!(+2);
        let before = observing_night(datetime!(2026-06-01 23:59:59 +02:00), o);
        let after = observing_night(datetime!(2026-06-02 00:00:01 +02:00), o);
        assert_eq!(before, date!(2026 - 06 - 01));
        assert_eq!(after, date!(2026 - 06 - 01));
    }

    #[test]
    fn dst_change_inside_a_night_keeps_one_night() {
        // Europe/Amsterdam 2026-03-29: clocks go 02:00 +01:00 -> 03:00 +02:00.
        // Caller resolves the zone to the offset in force at each frame.
        let before = observing_night(datetime!(2026-03-28 23:30 +01:00), offset!(+1));
        let after = observing_night(datetime!(2026-03-29 03:30 +02:00), offset!(+2));
        assert_eq!(before, date!(2026 - 03 - 28));
        assert_eq!(after, date!(2026 - 03 - 28));
        // Noon the next day (+02:00) starts the next night.
        assert_eq!(
            observing_night(datetime!(2026-03-29 12:00 +02:00), offset!(+2)),
            date!(2026 - 03 - 29)
        );
    }

    #[test]
    fn noon_is_the_boundary() {
        let o = offset!(-5);
        assert_eq!(
            observing_night(datetime!(2026-03-10 11:59:59 -05:00), o),
            date!(2026 - 03 - 09)
        );
        assert_eq!(
            observing_night(datetime!(2026-03-10 12:00:00 -05:00), o),
            date!(2026 - 03 - 10)
        );
    }

    #[test]
    fn input_offset_is_irrelevant_only_the_instant_counts() {
        // 23:30 UTC on the 22nd is 00:30 on the 23rd at +01:00: night of the 22nd.
        let at = datetime!(2026-12-22 23:30 UTC);
        assert_eq!(observing_night(at, offset!(+1)), date!(2026 - 12 - 22));
        // At +13:00 it is 12:30 on the 23rd: the next night.
        assert_eq!(observing_night(at, offset!(+13)), date!(2026 - 12 - 23));
    }

    #[test]
    fn year_boundary_goes_back_a_year() {
        assert_eq!(
            observing_night(datetime!(2027-01-01 03:00 UTC), UtcOffset::UTC),
            date!(2026 - 12 - 31)
        );
    }

    #[test]
    fn longitude_uses_mean_solar_time() {
        // 0°: UTC itself. 11:59 UTC is still the previous night.
        let lon0 = Angle::from_degrees(0.0);
        assert_eq!(
            observing_night_at_longitude(datetime!(2026-12-23 11:59 UTC), lon0).unwrap(),
            date!(2026 - 12 - 22)
        );
        // 90°W is UTC-6 h: 17:59 UTC is 11:59 local, 18:00 UTC is noon.
        let w = Angle::from_degrees(-90.0);
        assert_eq!(
            observing_night_at_longitude(datetime!(2026-12-23 17:59 UTC), w).unwrap(),
            date!(2026 - 12 - 22)
        );
        assert_eq!(
            observing_night_at_longitude(datetime!(2026-12-23 18:00 UTC), w).unwrap(),
            date!(2026 - 12 - 23)
        );
    }

    #[test]
    fn longitude_rejects_bad_input() {
        let at = datetime!(2026-12-23 00:00 UTC);
        assert!(observing_night_at_longitude(at, Angle::from_degrees(181.0)).is_err());
        assert!(observing_night_at_longitude(at, Angle::from_degrees(f64::NAN)).is_err());
    }

    #[test]
    fn bounds_are_24h_and_contain_their_night() {
        let o = offset!(+9);
        let (s, e) = observing_night_bounds(date!(2026 - 12 - 22), o);
        assert_eq!(e - s, Duration::hours(24));
        assert_eq!(observing_night(s, o), date!(2026 - 12 - 22));
        assert_eq!(
            observing_night(e - Duration::seconds(1), o),
            date!(2026 - 12 - 22)
        );
        assert_eq!(observing_night(e, o), date!(2026 - 12 - 23));
    }
}
