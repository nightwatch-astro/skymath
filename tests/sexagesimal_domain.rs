// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Property check that formatted sexagesimal output stays inside the
//! sexagesimal domain: neither the minutes nor the seconds field may reach 60,
//! the hours field stays below 24 and the degrees field at or below 90.
//!
//! Hand-picked cases do not cover this: the defect it guards against was a
//! float-error tail at rounding carries. Random doubles almost never land on a
//! carry boundary, so the strategy builds values on and next to the boundaries
//! (a whole display unit minus half the last printed place, jittered by float
//! noise) as well as on a millidegree grid over the display domain.
//! It replaces an exhaustive 0.9 s millidegree sweep.

use proptest::prelude::*;
use skymath::{format_dec, format_ra, Angle, Separator, SexaStyle};

fn style(seconds_places: u8) -> SexaStyle {
    SexaStyle {
        separator: Separator::Colons,
        seconds_places,
    }
}

#[test]
fn rounding_carry_reaches_the_minute_field() {
    let integer_seconds = style(0);
    assert_eq!(
        format_ra(Angle::from_degrees(15.25), integer_seconds),
        "01:01:00"
    );
    assert_eq!(
        format_ra(Angle::from_degrees(16.0), integer_seconds),
        "01:04:00"
    );
    assert_eq!(
        format_dec(Angle::from_degrees(-89.85), integer_seconds),
        "-89:51:00"
    );
    assert_eq!(
        format_ra(Angle::from_degrees(63.75), style(2)),
        "04:15:00.00"
    );
}

/// 59.9996 arcseconds at two places carries through the minute into the
/// degrees field; the range property alone would accept `+10:00:00.00`.
#[test]
fn rounding_carry_reaches_the_degrees_field() {
    let degrees = 10.0 + 59.0 / 60.0 + 59.9996 / 3600.0;
    assert_eq!(
        format_dec(Angle::from_degrees(degrees), style(2)),
        "+11:00:00.00"
    );
    assert_eq!(
        format_dec(Angle::from_degrees(-degrees), style(2)),
        "-11:00:00.00"
    );
}

/// Degrees for display unit `k` (one unit = `unit_degrees`), shifted by `shift`
/// units. Shifts of `-0.5 * 10^-places` sit exactly on a rounding carry.
fn near_boundary(k: u32, unit_degrees: f64, places: u8, jitter: i8) -> f64 {
    let half_place = 0.5 * 10f64.powi(-i32::from(places));
    (f64::from(k) - half_place + f64::from(jitter) * 1e-9) * unit_degrees
}

/// Field values of `hh:mm:ss[.sss]`, sign stripped: (leading, minutes, seconds).
fn fields(formatted: &str) -> (u32, u32, f64) {
    let mut parts = formatted.trim_start_matches(['+', '-']).split(':');
    let lead = parts
        .next()
        .expect("leading field")
        .parse()
        .expect("integer leading field");
    let minutes = parts
        .next()
        .expect("minutes field")
        .parse()
        .expect("integer minutes field");
    let seconds = parts
        .next()
        .expect("seconds field")
        .parse()
        .expect("numeric seconds field");
    (lead, minutes, seconds)
}

proptest! {
    /// RA: hours < 24, minutes < 60, seconds < 60 for any value, including
    /// values within float noise of a rounding carry.
    #[test]
    fn ra_fields_stay_in_the_sexagesimal_domain(
        places in prop_oneof![Just(0u8), Just(2u8), Just(5u8)],
        millidegrees in 0u32..360_000,
        k in 1u32..=86_400,
        jitter in -3i8..=3,
        on_boundary in any::<bool>(),
    ) {
        let degrees = if on_boundary {
            near_boundary(k, 15.0 / 3600.0, places, jitter)
        } else {
            f64::from(millidegrees) / 1000.0
        };
        let formatted = format_ra(Angle::from_degrees(degrees), style(places));
        let (h, m, s) = fields(&formatted);
        prop_assert!(h < 24 && m < 60 && s < 60.0, "{degrees} -> {formatted}");
    }

    /// Dec: degrees <= 90, minutes < 60, seconds < 60 over [-90, 90], with the
    /// same carry-boundary coverage.
    #[test]
    fn dec_fields_stay_in_the_sexagesimal_domain(
        places in prop_oneof![Just(0u8), Just(2u8), Just(5u8)],
        millidegrees in -90_000i32..=90_000,
        k in 1u32..=324_000,
        jitter in -3i8..=3,
        negative in any::<bool>(),
        on_boundary in any::<bool>(),
    ) {
        let degrees = if on_boundary {
            let magnitude = near_boundary(k, 1.0 / 3600.0, places, jitter);
            if negative { -magnitude } else { magnitude }
        } else {
            f64::from(millidegrees) / 1000.0
        };
        let formatted = format_dec(Angle::from_degrees(degrees), style(places));
        let (d, m, s) = fields(&formatted);
        prop_assert!(d <= 90 && m < 60 && s < 60.0, "{degrees} -> {formatted}");
    }
}
