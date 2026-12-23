// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Solar position and twilight times.
//!
//! Provenance: written fresh from Meeus, *Astronomical Algorithms* 2nd ed.,
//! ch. 25 ("low accuracy" apparent Sun — mean longitude, three-term equation
//! of centre, aberration and Ω-nutation corrections), accurate to ~0.01°
//! (36″), inside the crate's 1′ contract. Twilight solves the Sun's altitude
//! crossings with the moving-body iteration of the analytic solver. UTC is
//! used where Meeus specifies dynamical time — ΔT ≈ 70 s shifts the solar
//! longitude by ~3″, i.e. twilight instants by ~3 s.

use ::time::{Duration, OffsetDateTime};

use crate::angle::Angle;
use crate::coords::{precess, Equatorial};
use crate::frames::mean_obliquity;
use crate::observer::{moving_body_crossings, CrossingOutcome, Location};
use crate::time::{julian_date, julian_epoch_of};

/// J2000.0 as a Julian date (shared with `time`; redeclared to keep the
/// module self-contained).
const J2000_JD: f64 = 2_451_545.0;
/// Mean rate of the Sun's right ascension, degrees/day.
const MEAN_SUN_RA_DEG_PER_DAY: f64 = 0.985_647;

/// Apparent solar ecliptic longitude (degrees) and Sun–Earth distance (AU)
/// at `at`, plus the Ω-corrected obliquity (radians) for the same instant.
pub(crate) fn solar_coords(at: OffsetDateTime) -> (f64, f64, f64) {
    let t = (julian_date(at) - J2000_JD) / 36_525.0;

    // Mean longitude, mean anomaly, eccentricity (Meeus 25.2–25.4).
    let l0 = 280.466_46 + 36_000.769_83 * t + 0.000_303_2 * t * t;
    let m = (357.529_11 + 35_999.050_29 * t - 0.000_153_7 * t * t).to_radians();
    let e = 0.016_708_634 - 0.000_042_037 * t - 0.000_000_126_7 * t * t;

    // Equation of centre and true anomaly.
    let c = (1.914_602 - 0.004_817 * t - 0.000_014 * t * t) * m.sin()
        + (0.019_993 - 0.000_101 * t) * (2.0 * m).sin()
        + 0.000_289 * (3.0 * m).sin();
    let true_longitude = l0 + c;
    let nu = m + c.to_radians();

    // Radius vector (25.5) and apparent longitude (aberration + Ω term).
    let r = 1.000_001_018 * (1.0 - e * e) / (1.0 + e * nu.cos());
    let omega = (125.04 - 1_934.136 * t).to_radians();
    let lambda = (true_longitude - 0.005_69 - 0.004_78 * omega.sin()).rem_euclid(360.0);

    // Obliquity corrected for the same Ω term (Meeus 25.8).
    let eps = mean_obliquity(at) + (0.002_56 * omega.cos()).to_radians();
    (lambda, r, eps)
}

/// Apparent geocentric solar position (equatorial, epoch of date). Feeds
/// [`twilight`] and [`crate::moon_phase_angle`] internally.
///
/// Meeus ch. 25 low-accuracy method: ~0.01° (36″), inside the crate's ≤1′
/// contract (pinned against AstroPy `get_sun`).
///
/// ```
/// use skymath::sun_position;
/// use time::macros::datetime;
///
/// // Meeus example 25.a.
/// let sun = sun_position(datetime!(1992-10-13 00:00 UTC));
/// assert!((sun.ra().degrees() - 198.38083).abs() < 5e-3);
/// assert!((sun.dec().degrees() + 7.78507).abs() < 5e-3);
/// ```
pub fn sun_position(at: OffsetDateTime) -> Equatorial {
    let (lambda, _, eps) = solar_coords(at);
    let lambda = lambda.to_radians();

    let ra = (lambda.sin() * eps.cos()).atan2(lambda.cos());
    let dec = (eps.sin() * lambda.sin()).asin();
    Equatorial::at_epoch(
        Angle::from_radians(ra).normalized_0_360(),
        Angle::from_radians(dec),
        julian_epoch_of(at),
    )
    .expect("rotation output is in domain by construction")
}

/// A twilight definition: how far below the geometric horizon the Sun must
/// sit for the sky to count as dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Twilight {
    /// Sun below −6°.
    Civil,
    /// Sun below −12°.
    Nautical,
    /// Sun below −18° — fully dark for deep-sky imaging.
    Astronomical,
}

impl Twilight {
    /// The solar altitude threshold this definition uses.
    ///
    /// ```
    /// use skymath::Twilight;
    ///
    /// assert_eq!(Twilight::Astronomical.threshold().degrees(), -18.0);
    /// ```
    #[must_use]
    pub fn threshold(self) -> Angle {
        Angle::from_degrees(match self {
            Twilight::Civil => -6.0,
            Twilight::Nautical => -12.0,
            Twilight::Astronomical => -18.0,
        })
    }
}

/// Outcome of a twilight query for one night.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TwilightOutcome {
    /// Darkness begins at `dusk` and ends at `dawn` (UTC), bracketing the
    /// Sun's lower culmination nearest the queried instant.
    Night {
        /// Evening: the Sun descends through the threshold.
        dusk: OffsetDateTime,
        /// Morning: the Sun ascends back through it.
        dawn: OffsetDateTime,
    },
    /// The Sun never descends below the threshold that night (bright summer
    /// nights, midnight sun).
    NeverDark,
    /// The Sun never ascends above the threshold (polar winter): dark
    /// throughout.
    AlwaysDark,
}

/// Dusk and dawn instants for the night whose solar lower culmination is
/// nearest `night_of`, at the darkness level `kind`.
///
/// Matches astroplan's twilight instants within ±60 s (the Sun's altitude
/// changes ~1° per 4 minutes at mid-latitudes; the 0.01° solar-position
/// accuracy contributes only a few seconds).
///
/// ```
/// use skymath::{twilight, Location, Twilight, TwilightOutcome};
/// use time::OffsetDateTime;
///
/// let site = Location::parse("+52 05 32", "+004 18 27", 6.0)?;
/// match twilight(Twilight::Astronomical, OffsetDateTime::now_utc(), &site) {
///     TwilightOutcome::Night { dusk, dawn } => println!("dark {dusk} to {dawn}"),
///     TwilightOutcome::NeverDark => println!("never astronomically dark tonight"),
///     TwilightOutcome::AlwaysDark => println!("dark around the clock"),
/// }
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn twilight(kind: Twilight, night_of: OffsetDateTime, site: &Location) -> TwilightOutcome {
    match moving_body_crossings(sun_position, kind.threshold(), night_of, site, 180.0) {
        CrossingOutcome::AlwaysAbove => TwilightOutcome::NeverDark,
        CrossingOutcome::NeverAbove => TwilightOutcome::AlwaysDark,
        CrossingOutcome::Crosses { rise, set } => TwilightOutcome::Night {
            dusk: set,
            dawn: rise,
        },
    }
}

/// The next instant at or after `from` when `target` culminates at local
/// midnight for every observer: the Sun's right ascension equals the target's
/// right ascension plus 180° ("opposition" in the amateur sense, the date a
/// target is best placed). The result is geocentric, so it does not depend on
/// a site; the target transits at the site's anti-solar time that night.
///
/// **Epoch contract.** `target` may be in any epoch ([`crate::Epoch`]: J2000 or of
/// date). Both sides are compared at the *same* epoch: at each trial instant
/// `t` the target is precessed to `julian_epoch_of(t)` and compared with
/// [`sun_position`] of `t`, which is also of date. Comparing a J2000 target
/// with an of-date Sun instead would be off by the precession accumulated
/// since 2000, about 0.4° or 0.4 day in 2026. A planet or any other target
/// that moves is out of scope: the target is fixed on the sky.
///
/// **Method.** The Sun's right ascension rises monotonically at 0.91° to
/// 1.10° per day, so the answer is the single root of the wrapped
/// difference. The mean rate gives a guess, then bisection over ±30 days
/// narrows it to a second; there is no day-by-day scan. The accuracy is that
/// of the solar position (~0.01°, about 15 minutes of Sun motion; checked
/// against `astronomy-engine` within 30 minutes). When `from` is already at
/// the root the result is `from`, and the next one is a year later.
///
/// ```
/// use skymath::{next_opposition, Angle, Equatorial};
/// use time::macros::datetime;
///
/// let m31 = Equatorial::j2000(Angle::from_degrees(10.6847), Angle::from_degrees(41.2688))?;
/// let t = next_opposition(m31, datetime!(2026-12-22 00:00 UTC));
/// // M31 is at midnight culmination in early October.
/// assert_eq!((t.year(), u8::from(t.month())), (2027, 10));
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn next_opposition(target: Equatorial, from: OffsetDateTime) -> OffsetDateTime {
    // Wrapped degrees by which the Sun's RA is ahead of the anti-target RA.
    let ahead = |t: OffsetDateTime| {
        let of_date = precess(target, julian_epoch_of(t));
        Angle::from_degrees(sun_position(t).ra().degrees() - of_date.ra().degrees() - 180.0)
            .normalized_pm_180()
            .degrees()
    };
    // Degrees the Sun still has to advance, in [0, 360).
    // Within 1e-4° (~9 s of Sun motion), `from` is the root: bisection leaves
    // that much slack, and without it a repeat call would skip a year.
    let to_go = (-ahead(from)).rem_euclid(360.0);
    let to_go = if to_go > 360.0 - 1e-4 { 0.0 } else { to_go };
    let guess = from + Duration::seconds_f64(to_go / MEAN_SUN_RA_DEG_PER_DAY * 86_400.0);
    let (mut lo, mut hi) = (guess - Duration::days(30), guess + Duration::days(30));
    // 60 days / 2^22 < 2 s.
    for _ in 0..22 {
        let mid = lo + (hi - lo) / 2;
        if ahead(mid) < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let root: OffsetDateTime = lo + (hi - lo) / 2;
    root.max(from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::time::macros::datetime;

    #[test]
    fn meeus_25a_solar_position() {
        // Meeus example 25.a — 1992-10-13T00:00 TD (fed as UTC per R18):
        // apparent λ = 199.90895°(±ΔT drift ~0.003″), R = 0.99766 AU,
        // apparent α = 198.38083°, δ = −7.78507°.
        let at = datetime!(1992-10-13 00:00 UTC);
        let (lambda, r, _) = solar_coords(at);
        assert!((lambda - 199.908_95).abs() < 5e-4, "λ = {lambda}");
        assert!((r - 0.997_66).abs() < 1e-5, "R = {r}");

        let p = sun_position(at);
        assert!(
            (p.ra().degrees() - 198.380_83).abs() < 5e-3,
            "α {}",
            p.ra().degrees()
        );
        assert!(
            (p.dec().degrees() + 7.785_07).abs() < 5e-3,
            "δ {}",
            p.dec().degrees()
        );
    }

    #[test]
    fn twilight_thresholds() {
        for (kind, expect) in [
            (Twilight::Civil, -6.0),
            (Twilight::Nautical, -12.0),
            (Twilight::Astronomical, -18.0),
        ] {
            assert!((kind.threshold().degrees() - expect).abs() < 1e-12);
        }
    }
}
