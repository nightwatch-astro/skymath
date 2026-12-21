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

// The harnesses above feed arbitrary text, which almost never parses, so they
// mostly prove "no panic". The ones below build well-formed text from
// arbitrary integers; every such input must parse, which exercises the
// success path and the value checks.

#[test]
fn fuzz_valid_ra_dec_always_parse() {
    bolero::check!()
        .with_type::<(u8, u8, u8, u8, u8, u8, bool)>()
        .with_iterations(ITERATIONS)
        .for_each(|&(h, m, s, d, dm, ds, south)| {
            let (h, m, s) = (h % 24, m % 60, s % 60);
            let (d, dm, ds) = (d % 90, dm % 60, ds % 60);
            let sign = if south { '-' } else { '+' };
            let ra = format!("{h:02}:{m:02}:{s:02}");
            let dec = format!("{sign}{d:02}:{dm:02}:{ds:02}");

            let ra_parsed = parse_ra(&ra, ParseMode::Strict).expect(&ra);
            let want_ra = (f64::from(h) + f64::from(m) / 60.0 + f64::from(s) / 3600.0) * 15.0;
            assert!((ra_parsed.degrees() - want_ra).abs() < 1e-9, "{ra}");

            let dec_parsed = parse_dec(&dec, ParseMode::Strict).expect(&dec);
            let magnitude = f64::from(d) + f64::from(dm) / 60.0 + f64::from(ds) / 3600.0;
            let want_dec = if south { -magnitude } else { magnitude };
            assert!((dec_parsed.degrees() - want_dec).abs() < 1e-9, "{dec}");

            let pair = Equatorial::parse_j2000(&ra, &dec, ParseMode::Strict).expect(&ra);
            assert!((pair.ra().degrees() - want_ra).abs() < 1e-9, "{ra}");
            assert!((pair.dec().degrees() - want_dec).abs() < 1e-9, "{dec}");
        });
}

#[test]
fn fuzz_valid_location_always_parses() {
    bolero::check!()
        .with_type::<(u8, u8, u8, u8, u8, u8, bool, bool)>()
        .with_iterations(ITERATIONS)
        .for_each(|&(d, m, s, d2, m2, s2, south, west)| {
            let (d, m, s) = (d % 90, m % 60, s % 60);
            let (d2, m2, s2) = (d2 % 180, m2 % 60, s2 % 60);
            let lat = format!("{}{d:02} {m:02} {s:02}", if south { '-' } else { '+' });
            let lon = format!("{}{d2:03} {m2:02} {s2:02}", if west { '-' } else { '+' });
            let signed = |negative: bool, d: u8, m: u8, s: u8| {
                let magnitude = f64::from(d) + f64::from(m) / 60.0 + f64::from(s) / 3600.0;
                if negative {
                    -magnitude
                } else {
                    magnitude
                }
            };
            let want_lat = signed(south, d, m, s);
            let want_lon = signed(west, d2, m2, s2);

            let site = Location::parse(&lat, &lon, 0.0).expect(&lat);
            assert!((site.latitude().degrees() - want_lat).abs() < 1e-9, "{lat}");
            assert!(
                (site.longitude().degrees() - want_lon).abs() < 1e-9,
                "{lon}"
            );
        });
}

#[test]
fn fuzz_valid_date_obs_always_parses() {
    bolero::check!()
        .with_type::<(u16, u8, u8, u8, u8, u8)>()
        .with_iterations(ITERATIONS)
        .for_each(|&(year, month, day, hour, minute, second)| {
            let text = format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                1 + year % 9999,
                1 + month % 12,
                1 + day % 28,
                hour % 24,
                minute % 60,
                second % 60
            );
            let dt = parse_date_obs(&text).expect(&text);
            assert_eq!(format_date_obs(dt), text);
        });
}

#[test]
fn fuzz_valid_constellation_always_parses() {
    bolero::check!()
        .with_type::<(u8, u8)>()
        .with_iterations(ITERATIONS)
        .for_each(|&(index, case_mask)| {
            let expected = Constellation::ALL[usize::from(index) % Constellation::ALL.len()];
            // Bit i of the mask upper-cases letter i, so mixed spellings occur.
            let text: String = expected
                .abbreviation()
                .chars()
                .enumerate()
                .map(|(i, c)| {
                    if case_mask >> i & 1 == 1 {
                        c.to_ascii_uppercase()
                    } else {
                        c.to_ascii_lowercase()
                    }
                })
                .collect();
            assert_eq!(text.parse::<Constellation>(), Ok(expected), "{text}");
        });
}
