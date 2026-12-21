// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Known-value integration tests with explicit tolerances (SC-001, SC-005).
//!
//! Each block cites its reference. Tolerances here are the *internal* (strict)
//! bounds; the public contract is ≤ 1 arcminute.

use skymath::{
    alt_az, altitude_crossings, gmst, hour_angle, julian_epoch_of, lst, lunar_separation,
    moon_crossings, moon_position, moon_position_topocentric, separation, sun_position, transit,
    twilight, Angle, CrossingOutcome, Equatorial, Location, Twilight, TwilightOutcome,
};
use time::macros::datetime;

fn eq(ra: f64, dec: f64) -> Equatorial {
    Equatorial::j2000(Angle::from_degrees(ra), Angle::from_degrees(dec)).unwrap()
}

// ── US1: coordinates, parsing, geometry ────────────────────────────────────────

// ── US2: time scales & sidereal time ───────────────────────────────────────────

#[test]
fn lst_adds_east_longitude() {
    let at = datetime!(2026-07-11 18:00 UTC);
    let l = lst(at, Angle::from_degrees(60.0));
    let expect = (gmst(at).hours() + 4.0) % 24.0;
    assert!(
        (l.hours() - expect).abs() < 1e-9,
        "lst {} vs {expect}",
        l.hours()
    );
}

// ── US3: observer-local quantities ─────────────────────────────────────────────

fn leiden() -> Location {
    // ≈ Leiden Observatory; 52.155° N, 4.485° E.
    Location::parse("+52 09 18", "+4 29 06", 6.0).unwrap()
}

#[test]
fn site_parse_matches_decimal_to_a_tenth_arcsecond() {
    let l = leiden();
    assert!((l.latitude().degrees() - 52.155).abs() < 3e-5);
    assert!((l.longitude().degrees() - 4.485).abs() < 3e-5);
}

#[test]
fn circumpolar_target_is_always_above_the_horizon() {
    // Polaris (δ ≈ +89.26°) from 52° N never sets: min altitude ≈ 51.4°.
    let polaris = eq(37.9546, 89.2641);
    let outcome = altitude_crossings(
        polaris,
        Angle::from_degrees(0.0),
        datetime!(2026-07-11 22:00 UTC),
        &leiden(),
    );
    assert_eq!(outcome, CrossingOutcome::AlwaysAbove);
}

#[test]
fn far_southern_target_never_rises() {
    // δ = −60° from 52° N: max altitude ≈ −22°.
    let outcome = altitude_crossings(
        eq(83.0, -60.0),
        Angle::from_degrees(0.0),
        datetime!(2026-07-11 22:00 UTC),
        &leiden(),
    );
    assert_eq!(outcome, CrossingOutcome::NeverAbove);
}

#[test]
fn crossing_instants_sit_on_the_threshold() {
    // M31 from Leiden crosses a 30° window; the altitude at each crossing
    // instant must equal the threshold to well under an arcminute.
    let m31 = eq(10.6847, 41.2688);
    let site = leiden();
    let night = datetime!(2026-07-11 22:00 UTC);
    let threshold = Angle::from_degrees(30.0);
    let CrossingOutcome::Crosses { rise, set } = altitude_crossings(m31, threshold, night, &site)
    else {
        panic!("expected Crosses");
    };
    assert!(rise < set);
    for instant in [rise, set] {
        let alt = alt_az(m31, instant, &site).altitude;
        assert!(
            (alt.degrees() - 30.0).abs() * 60.0 < 0.5,
            "altitude at crossing: {}°",
            alt.degrees()
        );
    }
    // And the transit between them is above the window.
    let t = transit(m31, night, &site);
    assert!(rise < t && t < set);
    assert!(alt_az(m31, t, &site).altitude.degrees() > 30.0);
}

#[test]
fn grazing_threshold_yields_a_short_window() {
    // Threshold a hair below M31's maximum altitude from Leiden
    // (90 − |φ − δ| with the OF-DATE declination — the solver precesses
    // internally): the window must exist and be short.
    let m31 = eq(10.6847, 41.2688);
    let site = leiden();
    let night = datetime!(2026-07-11 22:00 UTC);
    let dec_of_date = skymath::precess(m31, skymath::julian_epoch_of(night))
        .dec()
        .degrees();
    let max_alt = 90.0 - (52.155 - dec_of_date);
    let outcome = altitude_crossings(m31, Angle::from_degrees(max_alt - 0.001), night, &site);
    let CrossingOutcome::Crosses { rise, set } = outcome else {
        panic!("expected a grazing Crosses, got {outcome:?}");
    };
    assert!(set - rise < time::Duration::minutes(30), "{}", set - rise);
}

#[test]
fn transit_hour_angle_within_five_seconds_of_time() {
    // 5 s of time = 0.0209° of hour angle (SC-001 bound for transit).
    let m31 = eq(10.6847, 41.2688);
    let site = leiden();
    let t = transit(m31, datetime!(2026-07-11 22:00 UTC), &site);
    let ha = hour_angle(m31, t, &site).degrees();
    assert!(ha.abs() < 0.021, "residual HA {ha}°");
}

// ── US4: frame conversions ─────────────────────────────────────────────────────

// ── 002 / US1: twilight ────────────────────────────────────────────────────────

#[test]
fn leiden_october_night_has_astronomical_darkness() {
    let site = leiden();
    let outcome = twilight(
        Twilight::Astronomical,
        datetime!(2026-10-15 23:00 UTC),
        &site,
    );
    let TwilightOutcome::Night { dusk, dawn } = outcome else {
        panic!("expected Night, got {outcome:?}");
    };
    assert!(dusk < dawn);
    // The window brackets local midnight (≈ 23:42 UTC at 4.485° E).
    assert!(dusk < datetime!(2026-10-15 23:42 UTC) && datetime!(2026-10-15 23:42 UTC) < dawn);
    // The Sun sits on the −18° threshold at both instants (the Sun descends
    // ~1°/4 min; 0.05° ≈ 12 s of solver residual).
    for instant in [dusk, dawn] {
        let alt = alt_az(sun_position(instant), instant, &site).altitude;
        assert!(
            (alt.degrees() + 18.0).abs() < 0.05,
            "sun altitude at boundary: {}°",
            alt.degrees()
        );
    }
}

#[test]
fn leiden_midsummer_is_never_astronomically_dark() {
    // Solar minimum altitude at 52.155° N near the June solstice is ≈ −14.4°,
    // above the −18° threshold — but civil darkness still occurs.
    let site = leiden();
    let night = datetime!(2026-06-21 23:00 UTC);
    assert_eq!(
        twilight(Twilight::Astronomical, night, &site),
        TwilightOutcome::NeverDark
    );
    assert!(matches!(
        twilight(Twilight::Civil, night, &site),
        TwilightOutcome::Night { .. }
    ));
}

#[test]
fn polar_winter_is_always_civil_dark() {
    // Longyearbyen (78.22° N) around the December solstice: solar maximum
    // altitude ≈ −11.7°, below the −6° civil threshold all day.
    let site = Location::new(
        Angle::from_degrees(78.2232),
        Angle::from_degrees(15.6267),
        0.0,
    )
    .unwrap();
    assert_eq!(
        twilight(Twilight::Civil, datetime!(2026-12-21 12:00 UTC), &site),
        TwilightOutcome::AlwaysDark
    );
}

// ── 002 / US2: lunar position & separation ─────────────────────────────────────

#[test]
fn moonrise_and_set_sit_on_the_horizon() {
    let site = leiden();
    let outcome = moon_crossings(
        Angle::from_degrees(0.0),
        datetime!(2026-07-11 22:00 UTC),
        &site,
    );
    let CrossingOutcome::Crosses { rise, set } = outcome else {
        panic!("expected Crosses, got {outcome:?}");
    };
    assert!(rise < set);
    // The topocentric Moon's altitude at the solved instants is ~0 (the Moon
    // moves ~0.5°/h, so a small solver residual is expected).
    for instant in [rise, set] {
        let alt = alt_az(moon_position_topocentric(instant, &site), instant, &site).altitude;
        assert!(
            alt.degrees().abs() < 0.1,
            "moon altitude at crossing: {}°",
            alt.degrees()
        );
    }
}

#[test]
fn lunar_separation_is_topocentric() {
    // The topocentric and geocentric separations differ by up to the lunar
    // parallax; the function must use the topocentric position.
    let site = leiden();
    let at = datetime!(2026-07-11 22:00 UTC);
    let m31 = eq(10.6847, 41.2688);
    let of_date = skymath::precess(m31, julian_epoch_of(at));
    let via_fn = lunar_separation(m31, at, &site);
    let topo = separation(moon_position_topocentric(at, &site), of_date);
    let geo = separation(moon_position(at), of_date);
    assert!((via_fn.degrees() - topo.degrees()).abs() < 1e-12);
    assert!(
        (via_fn.degrees() - geo.degrees()).abs() * 60.0 > 1.0,
        "topocentric correction should be visible at this geometry"
    );
}

#[test]
fn pollux_ecliptic_matches_meeus_13a() {
    // Meeus example 13.a: Pollux (β Gem) at α = 116.328942°, δ = +28.026183°
    // with the J2000 mean obliquity → λ = 113.215630°, β = +6.684170°.
    let pollux = eq(116.328942, 28.026183);
    let e = skymath::to_ecliptic(pollux, datetime!(2000-01-01 12:00 UTC));
    assert!(
        (e.lambda.degrees() - 113.215630).abs() * 3600.0 < 1.0,
        "λ = {}°",
        e.lambda.degrees()
    );
    assert!(
        (e.beta.degrees() - 6.684170).abs() * 3600.0 < 1.0,
        "β = {}°",
        e.beta.degrees()
    );
}
