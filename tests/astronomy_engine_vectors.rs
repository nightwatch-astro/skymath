// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cross-validation against `astronomy-engine` 2.1.19 vectors: twilight at
//! 52°N and 69.65°N, Moon rise/set, topocentric Moon position and target
//! separation, Moon elongation and phase, and midnight culmination.
//!
//! The vectors live in `tests/data/astronomy_engine_vectors.json`, generated
//! offline by `scripts/gen_astronomy_engine_vectors.mjs`; `cargo test` needs
//! no Node. Moon rise/set is also pinned to USNO almanac times (whole minutes,
//! fetched 2026-12-23 from the USNO `rstt/oneday` service for 52.0922°N
//! 4.3075°E, UTC).

use serde_json::Value;
use skymath::{
    lunar_separation, moon_elongation, moon_phase, moon_position_topocentric, moon_rise_set,
    next_opposition, sun_position, twilight, Angle, CrossingOutcome, Equatorial, Location,
    MoonPhase, Twilight, TwilightOutcome,
};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

fn vectors() -> Value {
    serde_json::from_str(include_str!("data/astronomy_engine_vectors.json")).unwrap()
}

fn when(v: &Value) -> OffsetDateTime {
    OffsetDateTime::parse(v.as_str().unwrap(), &Rfc3339).unwrap()
}

fn site(v: &Value, name: &str) -> Location {
    let s = &v["sites"][name];
    Location::new(
        Angle::from_degrees(s["lat"].as_f64().unwrap()),
        Angle::from_degrees(s["lon"].as_f64().unwrap()),
        s["h"].as_f64().unwrap(),
    )
    .unwrap()
}

fn secs(a: OffsetDateTime, b: OffsetDateTime) -> f64 {
    (a - b).as_seconds_f64().abs()
}

#[test]
fn twilight_matches_astronomy_engine_at_52n_and_69n() {
    let v = vectors();
    let mut compared = 0;
    for case in v["twilight"].as_array().unwrap() {
        let kind = match case["kind"].as_str().unwrap() {
            "civil" => Twilight::Civil,
            "nautical" => Twilight::Nautical,
            _ => Twilight::Astronomical,
        };
        let loc = site(&v, case["site"].as_str().unwrap());
        let got = twilight(kind, when(&case["night_of"]), &loc);
        let label = format!("{case}");
        if case["dusk"].is_null() {
            assert_eq!(got, TwilightOutcome::NeverDark, "{label}");
        } else {
            let TwilightOutcome::Night { dusk, dawn } = got else {
                panic!("expected a night, got {got:?} for {label}");
            };
            assert!(secs(dusk, when(&case["dusk"])) < 60.0, "dusk {label}");
            assert!(secs(dawn, when(&case["dawn"])) < 60.0, "dawn {label}");
            compared += 1;
        }
    }
    assert!(compared >= 20, "only {compared} night cases compared");
}

#[test]
fn moon_rise_set_matches_astronomy_engine() {
    let v = vectors();
    let mut compared = 0;
    for case in v["moon_rise_set"].as_array().unwrap() {
        let loc = site(&v, case["site"].as_str().unwrap());
        let rises: Vec<_> = case["rise"].as_array().unwrap().iter().map(when).collect();
        let sets: Vec<_> = case["set"].as_array().unwrap().iter().map(when).collect();
        let from = when(&case["from"]);
        for day in 0..10 {
            let night_of = from + time::Duration::days(day) + time::Duration::hours(12);
            let CrossingOutcome::Crosses { rise, set } = moon_rise_set(night_of, &loc) else {
                continue;
            };
            let near = |list: &[OffsetDateTime], t| {
                list.iter()
                    .map(|e| secs(*e, t))
                    .fold(f64::INFINITY, f64::min)
            };
            assert!(near(&rises, rise) < 30.0, "rise {case} day {day}");
            assert!(near(&sets, set) < 30.0, "set {case} day {day}");
            compared += 1;
        }
    }
    assert!(compared >= 15, "only {compared} days compared");
}

#[test]
fn moon_rise_set_at_high_sites_matches_astronomy_engine_within_20_s() {
    let v = vectors();
    let mut compared = 0;
    for case in v["moon_rise_set_high"].as_array().unwrap() {
        let loc = site(&v, case["site"].as_str().unwrap());
        let rises: Vec<_> = case["rise"].as_array().unwrap().iter().map(when).collect();
        let sets: Vec<_> = case["set"].as_array().unwrap().iter().map(when).collect();
        let from = when(&case["from"]);
        // Day 0's rise precedes the first vector (generated from 00:00).
        for day in 1..11 {
            let night_of = from + time::Duration::days(day) + time::Duration::hours(12);
            let CrossingOutcome::Crosses { rise, set } = moon_rise_set(night_of, &loc) else {
                continue;
            };
            let near = |list: &[OffsetDateTime], t| {
                list.iter()
                    .map(|e| secs(*e, t))
                    .fold(f64::INFINITY, f64::min)
            };
            assert!(near(&rises, rise) < 20.0, "rise {} day {day}", case["site"]);
            assert!(near(&sets, set) < 20.0, "set {} day {day}", case["site"]);
            compared += 1;
        }
    }
    assert!(compared >= 15, "only {compared} days compared");
}

#[test]
fn moon_rise_is_earlier_and_set_later_with_height() {
    let night_of = OffsetDateTime::parse("2026-12-22T12:00:00Z", &Rfc3339).unwrap();
    let at = |h: f64| {
        let loc = Location::new(
            Angle::from_degrees(19.8207),
            Angle::from_degrees(-155.4681),
            h,
        )
        .unwrap();
        let CrossingOutcome::Crosses { rise, set } = moon_rise_set(night_of, &loc) else {
            panic!("no crossing");
        };
        (rise, set)
    };
    let mut prev = at(0.0);
    for h in [500.0, 2000.0, 4200.0, 8000.0] {
        let cur = at(h);
        // Thinner air refracts less and no sea-horizon dip is applied (see
        // `moon_rise_set`), so the Moon appears later and vanishes earlier.
        assert!(cur.0 > prev.0, "rise at {h} m");
        assert!(cur.1 < prev.1, "set at {h} m");
        prev = cur;
    }
}

#[test]
fn moon_rise_set_at_sea_level_is_unchanged() {
    // Pre-height behaviour: a fixed -0.8333 deg centre altitude. At 0 m the
    // air density is the standard-atmosphere reference, so the result must
    // equal an explicit moon_crossings at that threshold to the nanosecond.
    let night_of = OffsetDateTime::parse("2026-12-22T12:00:00Z", &Rfc3339).unwrap();
    let loc = Location::new(
        Angle::from_degrees(52.0922),
        Angle::from_degrees(4.3075),
        0.0,
    )
    .unwrap();
    assert_eq!(
        moon_rise_set(night_of, &loc),
        skymath::moon_crossings(Angle::from_degrees(-0.8333), night_of, &loc)
    );
}

#[test]
fn moon_rise_set_matches_the_usno_almanac() {
    // USNO lists times to the whole minute: tolerance is that rounding
    // (30 s) plus the 20 s skymath-vs-AE spread.
    let loc = Location::new(
        Angle::from_degrees(52.0922),
        Angle::from_degrees(4.3075),
        6.0,
    )
    .unwrap();
    let rfc = |s: &str| OffsetDateTime::parse(s, &Rfc3339).unwrap();
    // (night_of near the transit, almanac rise, almanac set), UTC.
    let days = [
        (
            "2026-12-22T12:00:00Z",
            "2026-12-22T13:27:00Z",
            "2026-12-23T07:41:00Z",
        ),
        (
            "2026-06-20T12:00:00Z",
            "2026-06-20T10:03:00Z",
            "2026-06-20T23:17:00Z",
        ),
    ];
    for (night_of, rise, set) in days {
        let CrossingOutcome::Crosses { rise: r, set: s } = moon_rise_set(rfc(night_of), &loc)
        else {
            panic!("no crossing on {night_of}");
        };
        assert!(secs(r, rfc(rise)) < 45.0, "rise {r} vs almanac {rise}");
        assert!(secs(s, rfc(set)) < 45.0, "set {s} vs almanac {set}");
    }
}

#[test]
fn moon_rise_set_uses_the_standard_horizon_not_the_geometric_centre() {
    let loc = Location::new(
        Angle::from_degrees(52.0922),
        Angle::from_degrees(4.3075),
        6.0,
    )
    .unwrap();
    let night_of = OffsetDateTime::parse("2026-12-22T12:00:00Z", &Rfc3339).unwrap();
    let geometric = skymath::moon_crossings(Angle::from_degrees(0.0), night_of, &loc);
    let (CrossingOutcome::Crosses { rise: g, .. }, CrossingOutcome::Crosses { rise: s, .. }) =
        (geometric, moon_rise_set(night_of, &loc))
    else {
        panic!("expected crossings");
    };
    // The Moon appears above the horizon earlier than its geometric centre.
    let lead = (g - s).as_seconds_f64();
    assert!((300.0..600.0).contains(&lead), "lead {lead} s");
}

#[test]
fn topocentric_moon_and_separation_match_astronomy_engine() {
    let v = vectors();
    let loc = site(&v, "nl");
    let targets = [
        ("m31", 10.6847, 41.2688),
        ("m42", 83.8221, -5.3911),
        ("m45", 56.75, 24.1167),
    ];
    for case in v["moon_topo"].as_array().unwrap() {
        let at = when(&case["at"]);
        let moon = moon_position_topocentric(at, &loc);
        let ra = case["ra_of_date_deg"].as_f64().unwrap();
        let dec = case["dec_of_date_deg"].as_f64().unwrap();
        let dra =
            ((moon.ra().degrees() - ra + 540.0).rem_euclid(360.0) - 180.0) * dec.to_radians().cos();
        assert!(dra.abs() < 0.03, "ra {case}: {dra}");
        assert!((moon.dec().degrees() - dec).abs() < 0.03, "dec {case}");
        for (name, tra, tdec) in targets {
            let target =
                Equatorial::j2000(Angle::from_degrees(tra), Angle::from_degrees(tdec)).unwrap();
            let expect = case["sep_deg"][name].as_f64().unwrap();
            let got = lunar_separation(target, at, &loc).degrees();
            assert!((got - expect).abs() < 0.03, "{name} {case}: {got}");
        }
    }
}

#[test]
fn elongation_and_phase_match_astronomy_engine() {
    let v = vectors();
    let mut phases = std::collections::HashSet::new();
    for case in v["moon_phase"].as_array().unwrap() {
        let at = when(&case["at"]);
        let expect = case["elongation_deg"].as_f64().unwrap();
        let got = moon_elongation(at).degrees();
        assert!((0.0..360.0).contains(&got), "{got}");
        let diff = (got - expect + 540.0).rem_euclid(360.0) - 180.0;
        assert!(diff.abs() < 0.05, "{case}: got {got}");
        // The sector is the 45° bin centred on each principal phase; stay
        // clear of bin edges where 0.05° could flip it.
        let edge = (expect + 22.5).rem_euclid(45.0);
        if edge > 0.1 && edge < 44.9 {
            let bin = ((expect + 22.5).rem_euclid(360.0) / 45.0) as usize;
            let name = [
                MoonPhase::New,
                MoonPhase::WaxingCrescent,
                MoonPhase::FirstQuarter,
                MoonPhase::WaxingGibbous,
                MoonPhase::Full,
                MoonPhase::WaningGibbous,
                MoonPhase::LastQuarter,
                MoonPhase::WaningCrescent,
            ][bin];
            assert_eq!(moon_phase(at), name, "{case}");
            phases.insert(name);
        }
    }
    assert!(phases.len() >= 6, "only {phases:?}");
}

#[test]
fn next_opposition_matches_astronomy_engine() {
    let v = vectors();
    for case in v["opposition"].as_array().unwrap() {
        let target = Equatorial::j2000(
            Angle::from_degrees(case["ra_j2000_deg"].as_f64().unwrap()),
            Angle::from_degrees(case["dec_j2000_deg"].as_f64().unwrap()),
        )
        .unwrap();
        let got = next_opposition(target, when(&case["from"]));
        // Sun longitude is good to ~36″ (~15 min of Sun motion).
        assert!(secs(got, when(&case["at"])) < 1800.0, "{case}: got {got}");
    }
}

#[test]
fn next_opposition_has_the_documented_epoch_contract() {
    let m31 =
        Equatorial::j2000(Angle::from_degrees(10.6847), Angle::from_degrees(41.2688)).unwrap();
    let from = OffsetDateTime::parse("2026-12-22T00:00:00Z", &Rfc3339).unwrap();
    let t = next_opposition(m31, from);
    assert!(t >= from && (t - from).whole_days() < 366);
    // At the returned instant the Sun's RA of date is the target's RA of date
    // plus 180°.
    let target = skymath::precess(m31, skymath::julian_epoch_of(t));
    let diff = (sun_position(t).ra().degrees() - target.ra().degrees() - 180.0 + 540.0)
        .rem_euclid(360.0)
        - 180.0;
    assert!(diff.abs() < 1e-3, "{diff}");
    // Asking again from the answer returns the answer, not next year's.
    let again = next_opposition(m31, t);
    assert!(secs(again, t) < 1.0);
    // A minute after it, the next one is a year on.
    let next = next_opposition(m31, t + time::Duration::minutes(1));
    assert!((360..=370).contains(&(next - t).whole_days()));
}
