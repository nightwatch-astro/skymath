// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bolero harnesses for the text parsers.
//!
//! Under `cargo test`/`cargo nextest` each harness replays its corpus and runs
//! a bounded number of random inputs. `cargo bolero test <name>` fuzzes it
//! without that bound.
//!
//! Invariants: no parser panics on arbitrary text, and whatever a parser
//! accepts is a value inside the documented domain (finite, in range) that
//! the matching formatter can render and the parser accepts again.

use skymath::{
    format_date_obs, format_dec, format_ra, parse_date_obs, parse_dec, parse_ra, Constellation,
    Equatorial, Location, ParseMode, SexaStyle,
};

const ITERATIONS: usize = 500;

#[test]
fn fuzz_parse_ra_dec() {
    bolero::check!()
        .with_type::<(String, bool)>()
        .with_iterations(ITERATIONS)
        .for_each(|(text, lenient)| {
            let mode = if *lenient {
                ParseMode::Lenient
            } else {
                ParseMode::Strict
            };
            if let Ok(ra) = parse_ra(text, mode) {
                let degrees = ra.degrees();
                assert!(degrees.is_finite(), "RA {text:?} -> {degrees}");
                // Formatting an accepted RA must stay parseable.
                let again = parse_ra(&format_ra(ra, SexaStyle::default()), ParseMode::Lenient);
                assert!(again.is_ok(), "RA {text:?} re-format failed: {again:?}");
            }
            if let Ok(dec) = parse_dec(text, mode) {
                let degrees = dec.degrees();
                assert!(degrees.is_finite(), "Dec {text:?} -> {degrees}");
                let again = parse_dec(&format_dec(dec, SexaStyle::default()), ParseMode::Lenient);
                assert!(again.is_ok(), "Dec {text:?} re-format failed: {again:?}");
            }
        });
}

#[test]
fn fuzz_parse_equatorial_and_location() {
    bolero::check!()
        .with_type::<(String, String, bool)>()
        .with_iterations(ITERATIONS)
        .for_each(|(a, b, lenient)| {
            let mode = if *lenient {
                ParseMode::Lenient
            } else {
                ParseMode::Strict
            };
            if let Ok(p) = Equatorial::parse_j2000(a, b, mode) {
                assert!((0.0..360.0).contains(&p.ra().degrees()), "{a:?} {b:?}");
                assert!((-90.0..=90.0).contains(&p.dec().degrees()), "{a:?} {b:?}");
            }
            if let Ok(site) = Location::parse(a, b, 0.0) {
                assert!((-90.0..=90.0).contains(&site.latitude().degrees()));
                assert!((-180.0..=180.0).contains(&site.longitude().degrees()));
            }
        });
}

#[test]
fn fuzz_parse_date_obs() {
    bolero::check!()
        .with_type::<String>()
        .with_iterations(ITERATIONS)
        .for_each(|text| {
            if let Ok(dt) = parse_date_obs(text) {
                // Whatever parses must format back to something that parses
                // to the same instant.
                assert_eq!(parse_date_obs(&format_date_obs(dt)), Ok(dt), "{text:?}");
            }
        });
}

#[test]
fn fuzz_parse_constellation() {
    bolero::check!()
        .with_type::<String>()
        .with_iterations(ITERATIONS)
        .for_each(|text| {
            if let Ok(c) = text.parse::<Constellation>() {
                assert!(text.eq_ignore_ascii_case(c.abbreviation()), "{text:?}");
            }
        });
}
