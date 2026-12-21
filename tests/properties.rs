// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Property-based tests of the geometric invariants (SC-004).
//!
//! The separation/sexagesimal/precession properties are migrated from
//! target-match's suite (SC-002); offset and parse-mode properties are new.

use proptest::prelude::*;
use skymath::{
    apply_offset, circular_distance, constellation, format_dec, format_ra, gnomonic_project,
    gnomonic_unproject, parse_dec, parse_ra, precess, separation, tangent_offset,
    transport_position_angle, Angle, Constellation, Epoch, Equatorial, ParseMode, Separator,
    SexaStyle,
};

fn eq(ra: f64, dec: f64) -> Equatorial {
    Equatorial::j2000(Angle::from_degrees(ra), Angle::from_degrees(dec)).unwrap()
}

fn hi_res() -> SexaStyle {
    SexaStyle {
        separator: Separator::Colons,
        seconds_places: 5,
    }
}

proptest! {
    /// Separation is symmetric and bounded to [0, 180]°.
    #[test]
    fn separation_symmetric_and_bounded(
        ra1 in 0.0..360.0f64, dec1 in -90.0..90.0f64,
        ra2 in 0.0..360.0f64, dec2 in -90.0..90.0f64,
    ) {
        let (a, b) = (eq(ra1, dec1), eq(ra2, dec2));
        let ab = separation(a, b).degrees();
        let ba = separation(b, a).degrees();
        prop_assert!((ab - ba).abs() < 1e-9);
        prop_assert!((-1e-9..=180.0 + 1e-9).contains(&ab));
    }

    /// Sexagesimal format → parse round-trips to sub-milliarcsecond (strict mode).
    #[test]
    fn sexagesimal_round_trip(ra in 0.0..359.999f64, dec in -89.999..89.999f64) {
        let p = eq(ra, dec);
        let q = Equatorial::parse_j2000(
            &p.ra_sexagesimal(hi_res()),
            &p.dec_sexagesimal(hi_res()),
            ParseMode::Strict,
        ).unwrap();
        prop_assert!(separation(p, q).arcseconds() < 1e-2, "ra={ra} dec={dec}");
    }

    /// Space-separated (FITS style) formatting parses back identically in lenient mode.
    #[test]
    fn fits_style_round_trip(ra in 0.0..359.999f64, dec in -89.999..89.999f64) {
        let style = SexaStyle { separator: Separator::Spaces, seconds_places: 4 };
        let a = parse_ra(&format_ra(Angle::from_degrees(ra), style), ParseMode::Lenient).unwrap();
        let d = parse_dec(&format_dec(Angle::from_degrees(dec), style), ParseMode::Lenient).unwrap();
        prop_assert!((a.degrees() - ra).abs() * 3600.0 < 0.1, "ra {ra}");
        prop_assert!((d.degrees() - dec).abs() * 3600.0 < 0.1, "dec {dec}");
    }

    /// Precession to epoch-of-date and back is the identity (inverse consistency).
    #[test]
    fn precession_round_trip(ra in 0.0..360.0f64, dec in -89.0..89.0f64, year in 1900.0..2100.0f64) {
        let p = eq(ra, dec);
        let back = precess(precess(p, Epoch::OfDate(year)), Epoch::J2000);
        prop_assert!(separation(p, back).arcseconds() < 1e-3, "ra={ra} dec={dec} year={year}");
    }

    /// Tangent offset decompose → apply recovers the target position.
    #[test]
    fn offset_round_trip(
        ra1 in 0.0..360.0f64, dec1 in -89.0..89.0f64,
        ra2 in 0.0..360.0f64, dec2 in -89.0..89.0f64,
    ) {
        let (from, to) = (eq(ra1, dec1), eq(ra2, dec2));
        let back = apply_offset(from, tangent_offset(from, to));
        prop_assert!(
            separation(to, back).arcseconds() < 1e-3,
            "drift {} arcsec", separation(to, back).arcseconds()
        );
    }

    /// Parallel transport along a unique shortest arc and back preserves the
    /// local direction.
    #[test]
    fn position_angle_transport_round_trip(
        ra1 in 0.0..360.0f64, dec1 in -89.9..89.9f64,
        ra2 in 0.0..360.0f64, dec2 in -89.9..89.9f64,
        angle in -720.0..720.0f64,
    ) {
        let (from, to) = (eq(ra1, dec1), eq(ra2, dec2));
        prop_assume!(separation(from, to).degrees() < 179.999);
        let initial = Angle::from_degrees(angle);
        let at_to = transport_position_angle(from, to, initial).unwrap();
        let restored = transport_position_angle(to, from, at_to).unwrap();
        prop_assert!(
            circular_distance(initial, restored).degrees() < 1e-8,
            "from=({ra1},{dec1}) to=({ra2},{dec2}) angle={angle} restored={}",
            restored.degrees()
        );
        prop_assert!((0.0..360.0).contains(&at_to.degrees()));
    }

    /// Pole aliases with different right ascensions preserve the physical
    /// tangent direction when transported in both directions.
    #[test]
    fn pole_alias_transport_round_trip(
        from_ra in 0.0..360.0f64, to_ra in 0.0..360.0f64,
        angle in -720.0..720.0f64, north in any::<bool>(),
    ) {
        let dec = if north { 90.0 } else { -90.0 };
        let (from, to) = (eq(from_ra, dec), eq(to_ra, dec));
        let initial = Angle::from_degrees(angle);
        let at_to = transport_position_angle(from, to, initial).unwrap();
        let restored = transport_position_angle(to, from, at_to).unwrap();
        prop_assert!(circular_distance(initial, restored).degrees() < 1e-8);
        prop_assert!((0.0..360.0).contains(&at_to.degrees()));
    }

    /// Gnomonic projection and inverse projection recover every point inside
    /// an 80-degree radius of the tangent centre.
    #[test]
    fn gnomonic_round_trip(
        center_ra in 0.0..360.0f64, center_dec in -90.0..=90.0f64,
        separation_deg in 0.0..80.0f64, bearing_deg in 0.0..360.0f64,
    ) {
        let center = eq(center_ra, center_dec);
        let radial_offset = Angle::from_degrees(separation_deg);
        let bearing = Angle::from_degrees(bearing_deg);
        let point = apply_offset(center, skymath::TangentOffset {
            east: Angle::from_radians(radial_offset.radians() * bearing.radians().sin()),
            north: Angle::from_radians(radial_offset.radians() * bearing.radians().cos()),
        });
        let plane = gnomonic_project(center, point).unwrap();
        let restored = gnomonic_unproject(center, plane).unwrap();
        prop_assert!(
            separation(point, restored).arcseconds() < 1e-5,
            "center=({center_ra},{center_dec}) sep={separation_deg} bearing={bearing_deg} drift={}",
            separation(point, restored).arcseconds()
        );
        prop_assert!(plane.east.is_finite() && plane.north.is_finite());
    }
}

// ── US2: time properties ───────────────────────────────────────────────────────

use skymath::{datetime_to_mjd, gmst, mjd_to_datetime};
use time::macros::datetime;
use time::{Date, Duration, Month, PrimitiveDateTime, Time, UtcOffset};

proptest! {
    /// Calendar → MJD → calendar is lossless to well below planning grade.
    #[test]
    fn calendar_mjd_round_trip(
        year in 1859i32..2200, month in 1u8..=12, day in 1u8..=28,
        hour in 0u8..24, minute in 0u8..60, second in 0u8..60, milli in 0u16..1000,
    ) {
        let dt = PrimitiveDateTime::new(
            Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap(),
            Time::from_hms_milli(hour, minute, second, milli).unwrap(),
        );
        let back = mjd_to_datetime(datetime_to_mjd(dt)).unwrap();
        prop_assert!((back - dt).abs() < Duration::microseconds(5), "{dt} -> {back}");
    }

    /// GMST depends on the instant, not the civil offset it is written in.
    #[test]
    fn gmst_offset_invariant(
        secs in -1_000_000_000i64..1_000_000_000,
        offset_minutes in -720i32..=840,
    ) {
        let instant = datetime!(2000-01-01 12:00 UTC) + Duration::seconds(secs);
        let offset = UtcOffset::from_whole_seconds(offset_minutes * 60).unwrap();
        let rewritten = instant.to_offset(offset);
        prop_assert!((gmst(instant).hours() - gmst(rewritten).hours()).abs() < 1e-9);
    }
}

// ── US3: observer properties ───────────────────────────────────────────────────

use skymath::{hour_angle, parallactic_angle, Location};

proptest! {
    /// The parallactic angle is 0 at transit and carries the hour angle's
    /// sign either side of the meridian (northern site, target south of the
    /// zenith so the atan2 denominator stays positive).
    #[test]
    fn parallactic_angle_tracks_the_meridian(
        ra in 0.0..360.0f64,
        dec in -20.0..40.0f64,
        minutes in -180i64..=180,
    ) {
        let site = Location::new(
            Angle::from_degrees(52.0), Angle::from_degrees(4.5), 0.0,
        ).unwrap();
        let target = eq(ra, dec);
        let t0 = skymath::transit(target, datetime!(2026-07-11 22:00 UTC), &site);

        let q_transit = parallactic_angle(target, t0, &site).degrees();
        prop_assert!(q_transit.abs() < 0.1, "q at transit: {q_transit}°");

        let t = t0 + Duration::minutes(minutes);
        let ha = hour_angle(target, t, &site).degrees();
        let q = parallactic_angle(target, t, &site).degrees();
        if ha.abs() > 0.5 {
            prop_assert!(
                q.signum() == ha.signum(),
                "q {q}° vs HA {ha}° must share a sign"
            );
        }
    }
}

// ── 002: sun & moon properties ─────────────────────────────────────────────────

use skymath::{
    moon_avoidance_lorentzian, moon_illumination, sun_position, twilight, Twilight, TwilightOutcome,
};

proptest! {
    /// Twilight never fabricates instants: every latitude yields a typed
    /// outcome, and Night boundaries actually sit on the threshold (SC-003).
    #[test]
    fn twilight_outcomes_are_typed_across_latitudes(
        lat in -80.0..80.0f64,
        day_offset in 0i64..365,
    ) {
        let site = Location::new(Angle::from_degrees(lat), Angle::from_degrees(4.5), 0.0).unwrap();
        let night = datetime!(2026-01-01 23:00 UTC) + Duration::days(day_offset);
        match twilight(Twilight::Astronomical, night, &site) {
            TwilightOutcome::Night { dusk, dawn } => {
                prop_assert!(dusk < dawn, "dusk {dusk} not before dawn {dawn}");
                let alt = skymath::alt_az(sun_position(dusk), dusk, &site).altitude.degrees();
                prop_assert!((alt + 18.0).abs() < 0.25, "lat {lat}: dusk altitude {alt}°");
            }
            TwilightOutcome::NeverDark | TwilightOutcome::AlwaysDark => {}
        }
    }

    /// The illuminated fraction is a fraction, and the avoidance criterion is
    /// bounded by its full-Moon maximum.
    #[test]
    fn illumination_and_avoidance_are_bounded(
        hours in 0i64..17_520, // two years of instants
        half_width in 0.5..15.0f64,
    ) {
        let at = datetime!(2026-01-01 00:00 UTC) + Duration::hours(hours);
        let k = moon_illumination(at);
        prop_assert!((0.0..=1.0).contains(&k), "k = {k}");
        let s = moon_avoidance_lorentzian(Angle::from_degrees(60.0), half_width, at);
        prop_assert!(s.degrees() > 0.0 && s.degrees() <= 60.0 + 1e-9, "S = {}", s.degrees());
    }
}

// ── US4: frame round-trips ─────────────────────────────────────────────────────

use skymath::{from_ecliptic, from_galactic, to_ecliptic, to_galactic};

proptest! {
    /// Galactic is an exact rotation: round-trips to within an arcsecond.
    #[test]
    fn galactic_round_trip(ra in 0.0..360.0f64, dec in -89.9..89.9f64) {
        let p = eq(ra, dec);
        let back = from_galactic(to_galactic(p));
        prop_assert!(
            separation(p, back).arcseconds() < 1.0,
            "drift {}″", separation(p, back).arcseconds()
        );
    }

    /// Ecliptic-of-date round-trips to within an arcsecond at any instant.
    #[test]
    fn ecliptic_round_trip(
        ra in 0.0..360.0f64, dec in -89.9..89.9f64, days in -18_000i64..18_000,
    ) {
        let at = datetime!(2000-01-01 12:00 UTC) + Duration::days(days);
        let p = eq(ra, dec);
        let back = from_ecliptic(to_ecliptic(p, at), at);
        prop_assert!(
            separation(p, back).arcseconds() < 1.0,
            "drift {}″ at {at}", separation(p, back).arcseconds()
        );
    }
}

proptest! {
    /// Constellation identification is total (FR-C1): every valid coordinate
    /// — poles and both sides of the 0ʰ/24ʰ RA seam included — resolves
    /// without panicking. (The result type is a closed enum, so membership in
    /// `Constellation::ALL` is not asserted; reachability of all 88 is pinned
    /// by `tests/astropy_vectors.rs`.)
    #[test]
    fn constellation_total_over_sphere(
        ra in prop_oneof![0.0..360.0f64, 0.0..0.01f64, 359.99..360.0f64],
        dec in prop_oneof![-90.0..=90.0f64, 89.9..=90.0f64, -90.0..=-89.9f64],
    ) {
        let found = constellation(eq(ra, dec));
        prop_assert_eq!(found.abbreviation().len(), 3);
    }
}

/// FR-C2: abbreviation ↔ variant round-trip, case-insensitive parsing, and
/// Display = full name, over all 88.
#[test]
fn constellation_abbreviation_round_trips() {
    for c in Constellation::ALL {
        let abbr = c.abbreviation();
        assert_eq!(abbr.parse::<Constellation>().unwrap(), c);
        assert_eq!(
            abbr.to_ascii_lowercase().parse::<Constellation>().unwrap(),
            c
        );
        assert_eq!(
            abbr.to_ascii_uppercase().parse::<Constellation>().unwrap(),
            c
        );
        assert_eq!(c.to_string(), c.name());
    }
    assert!("Foo".parse::<Constellation>().is_err());
}

// ── Angle arithmetic and wrapping ──────────────────────────────────────────────

use skymath::{axial_distance, circular_mean};

/// Relative tolerance for unit-conversion identities on values up to ~1e4.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * (1.0 + a.abs().max(b.abs()))
}

proptest! {
    /// Unit constructors and accessors agree with the fixed factors
    /// (1 h = 15°, 1° = 60′ = 3600″, 180° = π rad) and compose linearly.
    #[test]
    fn angle_units_and_arithmetic(a in -1.0e4..1.0e4f64, b in -1.0e4..1.0e4f64, k in -100.0..100.0f64) {
        let x = Angle::from_degrees(a);
        prop_assert!(close(x.arcminutes(), a * 60.0));
        prop_assert!(close(x.arcseconds(), a * 3600.0));
        prop_assert!(close(x.hours(), a / 15.0));
        prop_assert!(close(x.radians(), a.to_radians()));
        prop_assert!(close(Angle::from_hours(a).degrees(), a * 15.0));
        prop_assert!(close(Angle::from_arcminutes(a).degrees(), a / 60.0));
        prop_assert!(close(Angle::from_arcseconds(a).degrees(), a / 3600.0));
        prop_assert!(close((x + Angle::from_degrees(b)).degrees(), a + b));
        prop_assert!(close((x * k).degrees(), a * k));
        prop_assert!(close((x / 2.0).degrees(), a / 2.0));
        prop_assert!(close((-x).degrees(), -a));
    }

    /// Wrapping yields the documented ranges, keeps the same direction, and is
    /// idempotent, including for tiny negative inputs whose `+ 360` rounds up
    /// to the excluded end of the range.
    #[test]
    fn angle_normalization_ranges(
        a in prop_oneof![-1.0e5..1.0e5f64, -1.0e-12..1.0e-12f64, -1.0e-9..0.0f64]
    ) {
        let x = Angle::from_degrees(a);
        let n360 = x.normalized_0_360();
        prop_assert!((0.0..360.0).contains(&n360.degrees()), "{}", n360.degrees());
        prop_assert!(circular_distance(x, n360).degrees() < 1e-6);
        prop_assert!((n360.normalized_0_360().degrees() - n360.degrees()).abs() < 1e-9);

        let pm = x.normalized_pm_180().degrees();
        prop_assert!(pm > -180.0 && pm <= 180.0, "{pm}");
        prop_assert!(circular_distance(x, Angle::from_degrees(pm)).degrees() < 1e-6);

        let h = x.normalized_hours().hours();
        prop_assert!((0.0..24.0).contains(&h), "{h}");
    }

    /// Circular distance is a symmetric metric on the circle bounded by 180°,
    /// blind to whole turns; axial distance is bounded by 90° and blind to
    /// half turns on either argument.
    #[test]
    fn circular_and_axial_distance_invariants(a in -720.0..720.0f64, b in -720.0..720.0f64) {
        let (x, y) = (Angle::from_degrees(a), Angle::from_degrees(b));
        let d = circular_distance(x, y).degrees();
        prop_assert!((0.0..=180.0 + 1e-9).contains(&d), "{d}");
        prop_assert!((d - circular_distance(y, x).degrees()).abs() < 1e-9);
        prop_assert!(circular_distance(x, x).degrees() < 1e-9);
        let turned = circular_distance(Angle::from_degrees(a + 360.0), y).degrees();
        prop_assert!((d - turned).abs() < 1e-9);

        let ax = axial_distance(x, y).degrees();
        prop_assert!((0.0..=90.0 + 1e-9).contains(&ax), "{ax}");
        prop_assert!((ax - axial_distance(y, x).degrees()).abs() < 1e-9);
        let flipped = axial_distance(Angle::from_degrees(a + 180.0), y).degrees();
        prop_assert!((ax - flipped).abs() < 1e-9);
    }

    /// The circular mean of a single direction is that direction, and rotating
    /// every input rotates the mean by the same amount (so the 0°/360° seam
    /// has no special status).
    #[test]
    fn circular_mean_is_rotation_equivariant(
        angles in proptest::collection::vec(0.0..360.0f64, 1..8),
        shift in -360.0..360.0f64,
    ) {
        let base: Vec<Angle> = angles.iter().copied().map(Angle::from_degrees).collect();
        let shifted: Vec<Angle> = angles.iter().map(|d| Angle::from_degrees(d + shift)).collect();
        let (Some(m), Some(ms)) = (circular_mean(base.clone()), circular_mean(shifted)) else {
            return Err(TestCaseError::fail("non-empty input must have a mean"));
        };
        // A near-cancelling resultant has an arbitrary direction; skip it.
        let resultant = {
            let (s, c) = angles.iter().fold((0.0, 0.0), |(s, c), d| {
                (s + d.to_radians().sin(), c + d.to_radians().cos())
            });
            (s * s + c * c).sqrt() / angles.len() as f64
        };
        prop_assume!(resultant > 1e-3);
        prop_assert!(
            circular_distance(ms, m + Angle::from_degrees(shift)).degrees() < 1e-6,
            "mean {} shifted mean {} shift {shift}", m.degrees(), ms.degrees()
        );
        if angles.len() == 1 {
            prop_assert!(circular_distance(m, base[0]).degrees() < 1e-9);
        }
    }
}

// ── Equatorial components and FITS dates ───────────────────────────────────────

use skymath::{format_date_obs, parse_date_obs};

proptest! {
    /// `ra_hms`/`dec_dms` split the stored position into components that
    /// recombine to it, with minutes and seconds inside their fields.
    #[test]
    fn sexagesimal_components_recompose(ra in 0.0..360.0f64, dec in -90.0..=90.0f64) {
        let p = eq(ra, dec);
        let (h, m, s) = p.ra_hms();
        prop_assert!(h < 24 && m < 60 && (0.0..60.0).contains(&s), "{h} {m} {s}");
        let ra_back = (f64::from(h) + f64::from(m) / 60.0 + s / 3600.0) * 15.0;
        prop_assert!((ra_back - ra).abs() * 3600.0 < 1e-3, "ra {ra} -> {ra_back}");

        let (negative, d, m, s) = p.dec_dms();
        prop_assert!(d <= 90 && m < 60 && (0.0..60.0).contains(&s), "{d} {m} {s}");
        let magnitude = f64::from(d) + f64::from(m) / 60.0 + s / 3600.0;
        let dec_back = if negative { -magnitude } else { magnitude };
        prop_assert!((dec_back - dec).abs() * 3600.0 < 1e-3, "dec {dec} -> {dec_back}");
    }

    /// `parse_date_obs(format_date_obs(dt)) == dt` for every 4-digit-year
    /// instant at nanosecond resolution.
    #[test]
    fn date_obs_round_trip(
        year in 1000i32..=9999, ordinal in 1u16..=365,
        hour in 0u8..24, minute in 0u8..60, second in 0u8..60, nano in 0u32..1_000_000_000,
    ) {
        let dt = PrimitiveDateTime::new(
            Date::from_ordinal_date(year, ordinal).unwrap(),
            Time::from_hms_nano(hour, minute, second, nano).unwrap(),
        );
        let text = format_date_obs(dt);
        prop_assert_eq!(parse_date_obs(&text), Ok(dt), "{}", text);
    }
}
