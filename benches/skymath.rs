// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Divan benchmarks for the hot paths: sexagesimal parse/format, coordinate
//! and frame transforms, date/time conversion and the observer solvers.
//!
//! Run with `cargo bench`; `cargo bench --no-run` only checks they compile.

use std::hint::black_box;

use divan::Bencher;
use skymath::{
    alt_az, altitude_crossings, constellation, format_date_obs, format_dec, format_ra, gmst,
    julian_date, parse_date_obs, parse_dec, parse_ra, precess, separation, to_galactic, transit,
    twilight, Angle, Epoch, Equatorial, Location, ParseMode, SexaStyle, Twilight,
};
use time::macros::datetime;

fn main() {
    divan::main();
}

fn m31() -> Equatorial {
    Equatorial::j2000(Angle::from_degrees(10.6847), Angle::from_degrees(41.2688)).unwrap()
}

fn m110() -> Equatorial {
    Equatorial::j2000(Angle::from_degrees(10.0921), Angle::from_degrees(41.6853)).unwrap()
}

fn leiden() -> Location {
    Location::new(Angle::from_degrees(52.155), Angle::from_degrees(4.485), 6.0).unwrap()
}

mod sexagesimal {
    use super::*;

    #[divan::bench]
    fn parse_ra_strict() -> Angle {
        parse_ra(black_box("00:42:44.3"), ParseMode::Strict).unwrap()
    }

    #[divan::bench]
    fn parse_dec_lenient() -> Angle {
        parse_dec(black_box("-05 30 12.5"), ParseMode::Lenient).unwrap()
    }

    #[divan::bench]
    fn parse_j2000_pair() -> Equatorial {
        Equatorial::parse_j2000(
            black_box("00:42:44.3"),
            black_box("+41:16:09"),
            ParseMode::Strict,
        )
        .unwrap()
    }

    #[divan::bench]
    fn format_ra_default() -> String {
        format_ra(
            black_box(Angle::from_hours(0.712_306)),
            SexaStyle::default(),
        )
    }

    #[divan::bench]
    fn format_dec_default() -> String {
        format_dec(
            black_box(Angle::from_degrees(41.269_167)),
            SexaStyle::default(),
        )
    }
}

mod coordinates {
    use super::*;

    #[divan::bench]
    fn angular_separation() -> Angle {
        separation(black_box(m31()), black_box(m110()))
    }

    #[divan::bench]
    fn precess_to_2026() -> Equatorial {
        precess(black_box(m31()), Epoch::OfDate(2026.5))
    }

    #[divan::bench]
    fn equatorial_to_galactic() -> skymath::Galactic {
        to_galactic(black_box(m31()))
    }

    #[divan::bench]
    fn constellation_lookup() -> skymath::Constellation {
        constellation(black_box(m31()))
    }
}

mod time_scales {
    use super::*;

    #[divan::bench]
    fn parse_date_obs_fractional() -> time::PrimitiveDateTime {
        parse_date_obs(black_box("2026-07-11T22:15:03.25")).unwrap()
    }

    #[divan::bench]
    fn format_date_obs_fractional() -> String {
        format_date_obs(black_box(datetime!(2026-07-11 22:15:03.25)))
    }

    #[divan::bench]
    fn julian_date_of_instant() -> f64 {
        julian_date(black_box(datetime!(2026-07-11 22:00 UTC)))
    }

    #[divan::bench]
    fn greenwich_sidereal_time() -> Angle {
        gmst(black_box(datetime!(2026-07-11 22:00 UTC)))
    }
}

mod observer {
    use super::*;

    #[divan::bench]
    fn alt_az_transform(bencher: Bencher) {
        let (target, site) = (m31(), leiden());
        bencher.bench_local(|| {
            alt_az(
                black_box(target),
                black_box(datetime!(2026-07-11 22:00 UTC)),
                &site,
            )
        });
    }

    #[divan::bench]
    fn transit_solver(bencher: Bencher) {
        let (target, site) = (m31(), leiden());
        bencher.bench_local(|| {
            transit(
                black_box(target),
                black_box(datetime!(2026-07-11 22:00 UTC)),
                &site,
            )
        });
    }

    #[divan::bench]
    fn altitude_crossings_30_degrees(bencher: Bencher) {
        let (target, site) = (m31(), leiden());
        bencher.bench_local(|| {
            altitude_crossings(
                black_box(target),
                Angle::from_degrees(30.0),
                black_box(datetime!(2026-07-11 22:00 UTC)),
                &site,
            )
        });
    }

    #[divan::bench]
    fn astronomical_twilight(bencher: Bencher) {
        let site = leiden();
        bencher.bench_local(|| {
            twilight(
                Twilight::Astronomical,
                black_box(datetime!(2026-10-15 23:00 UTC)),
                &site,
            )
        });
    }
}
