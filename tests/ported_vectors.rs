// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Robustness property for the alt-azimuth transform. The cases were ported
//! from `gaker/astro-math` 0.2.1 (`src/tests/transforms.rs`, see NOTICE) — SC-003 — and are now one property.
//! Its Vega/Kitt Peak numeric vector lives in `tests/astropy_vectors.rs`.
//!
//! The donor cases (west-of-meridian azimuth wrap, polar observer, horizon
//! geometry that can push cos(az) past ±1) all assert finite, in-range output.
//! Provenance correction: the donor's Kitt Peak numbers claimed AstroPy
//! verification but were its own unprocessed geometric output (AstroPy
//! disagrees by ~10′ because the donor compared J2000 RA against of-date
//! sidereal time). The genuine AstroPy 8.0.1 values are pinned in
//! `tests/astropy_vectors.rs` (regenerable with `scripts/gen_astropy_vectors.py`).

use proptest::prelude::*;
use skymath::{alt_az, Angle, Equatorial, Location};
use time::macros::datetime;
use time::Duration;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// For any valid target, site (poles and equator included) and instant,
    /// `alt_az` returns finite altitude in [-90, 90] and azimuth in [0, 360).
    #[test]
    fn alt_az_output_is_finite_and_in_range(
        ra in 0.0..360.0f64,
        dec in -90.0..=90.0f64,
        lat in prop_oneof![-90.0..=90.0f64, 89.0..=90.0f64, -90.0..=-89.0f64, -0.01..=0.01f64],
        lon in -180.0..=180.0f64,
        hours in -100_000i64..100_000,
    ) {
        let target = Equatorial::j2000(Angle::from_degrees(ra), Angle::from_degrees(dec)).unwrap();
        let site = Location::new(Angle::from_degrees(lat), Angle::from_degrees(lon), 0.0).unwrap();
        let at = datetime!(2024-03-20 12:00 UTC) + Duration::hours(hours);
        let h = alt_az(target, at, &site);
        let (alt, az) = (h.altitude.degrees(), h.azimuth.degrees());
        prop_assert!((-90.0..=90.0).contains(&alt), "alt {alt}");
        prop_assert!((0.0..360.0).contains(&az), "az {az}");
    }
}
