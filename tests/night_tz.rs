// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! DST-correct observing nights by IANA zone (`tz` feature).
#![cfg(feature = "tz")]

use skymath::{observing_night_bounds_in_zone, observing_night_in_zone, Error};
use time::macros::{date, datetime, offset};
use time::{Date, Duration};

/// (zone, night spanning a spring-forward, night spanning a fall-back)
const CASES: [(&str, Date, Date); 3] = [
    (
        "America/Los_Angeles",
        date!(2026 - 03 - 07),
        date!(2026 - 10 - 31),
    ),
    (
        "Europe/Amsterdam",
        date!(2026 - 03 - 28),
        date!(2026 - 10 - 24),
    ),
    (
        "Australia/Sydney",
        date!(2026 - 10 - 03),
        date!(2026 - 04 - 04),
    ),
];

#[test]
fn dst_change_nights_are_23_and_25_hours() {
    for (zone, spring, fall) in CASES {
        let (s, e) = observing_night_bounds_in_zone(spring, zone).unwrap();
        assert_eq!(e - s, Duration::hours(23), "{zone} spring {spring}");
        let (s, e) = observing_night_bounds_in_zone(fall, zone).unwrap();
        assert_eq!(e - s, Duration::hours(25), "{zone} fall {fall}");
        // The night after a change is an ordinary 24 h one.
        let (s, e) = observing_night_bounds_in_zone(spring.next_day().unwrap(), zone).unwrap();
        assert_eq!(e - s, Duration::hours(24), "{zone} after spring");
    }
}

#[test]
fn bounds_are_local_noon_and_agree_with_the_night_of_each_instant() {
    for (zone, spring, fall) in CASES {
        for night in [spring, fall] {
            let (s, e) = observing_night_bounds_in_zone(night, zone).unwrap();
            let last = e - Duration::seconds(1);
            assert_eq!(
                observing_night_in_zone(s, zone).unwrap(),
                night,
                "{zone} start"
            );
            assert_eq!(
                observing_night_in_zone(last, zone).unwrap(),
                night,
                "{zone} end-1s"
            );
            assert_eq!(
                observing_night_in_zone(e, zone).unwrap(),
                night.next_day().unwrap(),
                "{zone} end"
            );
            assert_eq!(s.date(), night);
            assert_eq!((s.hour(), s.minute()), (12, 0));
            assert_eq!((e.hour(), e.minute()), (12, 0));
        }
    }
}

#[test]
fn half_past_midnight_stays_in_the_previous_evenings_night() {
    let cases = [
        // LA 00:30 PST on the spring-forward day.
        (
            datetime!(2026-03-08 08:30 UTC),
            "America/Los_Angeles",
            date!(2026 - 03 - 07),
        ),
        // LA 03:30 PDT, after the jump, same night.
        (
            datetime!(2026-03-08 10:30 UTC),
            "America/Los_Angeles",
            date!(2026 - 03 - 07),
        ),
        // Amsterdam 00:30 CET on 29 Mar.
        (
            datetime!(2026-03-28 23:30 UTC),
            "Europe/Amsterdam",
            date!(2026 - 03 - 28),
        ),
        // Sydney 00:30 AEST on 4 Oct.
        (
            datetime!(2026-10-03 14:30 UTC),
            "Australia/Sydney",
            date!(2026 - 10 - 03),
        ),
        // Ordinary winter night in Amsterdam.
        (
            datetime!(2026-12-22 23:30 UTC),
            "Europe/Amsterdam",
            date!(2026 - 12 - 22),
        ),
    ];
    for (at, zone, night) in cases {
        assert_eq!(
            observing_night_in_zone(at, zone).unwrap(),
            night,
            "{zone} {at}"
        );
    }
}

#[test]
fn repeated_fall_back_hour_stays_in_one_night() {
    // LA 2026-11-01: 01:30 PDT (08:30 UTC), then 01:30 PST (09:30 UTC).
    for at in [
        datetime!(2026-11-01 08:30 UTC),
        datetime!(2026-11-01 09:30 UTC),
    ] {
        assert_eq!(
            observing_night_in_zone(at, "America/Los_Angeles").unwrap(),
            date!(2026 - 10 - 31)
        );
    }
    // Noon PST is 20:00 UTC.
    assert_eq!(
        observing_night_in_zone(datetime!(2026-11-01 19:59 UTC), "America/Los_Angeles").unwrap(),
        date!(2026 - 10 - 31)
    );
    assert_eq!(
        observing_night_in_zone(datetime!(2026-11-01 20:00 UTC), "America/Los_Angeles").unwrap(),
        date!(2026 - 11 - 01)
    );
}

#[test]
fn bounds_carry_the_offset_in_force_at_each_end() {
    let (s, e) =
        observing_night_bounds_in_zone(date!(2026 - 03 - 07), "America/Los_Angeles").unwrap();
    assert_eq!(s.offset(), offset!(-8));
    assert_eq!(e.offset(), offset!(-7));
}

#[test]
fn unknown_zone_is_an_error() {
    assert_eq!(
        observing_night_in_zone(datetime!(2026-12-23 00:00 UTC), "Mars/Olympus"),
        Err(Error::UnknownTimeZone("Mars/Olympus".into()))
    );
    assert!(observing_night_bounds_in_zone(date!(2026 - 12 - 22), "Mars/Olympus").is_err());
}
