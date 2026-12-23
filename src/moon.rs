// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Lunar position, separation, illumination, rise/set, and moon-avoidance.
//!
//! Provenance: the geocentric position implements the truncated ELP-2000/82
//! theory of Meeus, *Astronomical Algorithms* 2nd ed., ch. 47; the periodic
//! term tables (47.A / 47.B) are ported from `saurvs/astro-rust`
//! (`src/lunar.rs`, MIT — see `NOTICE`).
//! Topocentric correction is Meeus ch. 40 (written fresh); illumination is
//! Meeus ch. 48; the moon-avoidance Lorentzian is the classic ACP/Berry
//! criterion. Accuracy: ~10″ (λ) / 4″ (β) geocentric truncation; treating
//! UTC as dynamical time adds ≤ ~40″ (the Moon moves ~0.55″/s of ΔT) — the
//! documented public claim is ≤2′ vs AstroPy, comfortably absorbed by the
//! planning contract for site-relative use once parallax (up to ~61′!) is
//! corrected via [`moon_position_topocentric`].

use ::time::OffsetDateTime;

use crate::angle::Angle;
use crate::coords::{precess, separation, Equatorial};
use crate::frames::mean_obliquity;
use crate::observer::{moving_body_crossings, CrossingOutcome, Location};
use crate::sun::solar_coords;
use crate::time::{julian_date, julian_epoch_of, lst};

const J2000_JD: f64 = 2_451_545.0;
/// Kilometres per astronomical unit (IAU 2012).
const KM_PER_AU: f64 = 149_597_870.7;
/// Mean synodic elongation rate of the Moon from the Sun, degrees/day.
const SYNODIC_RATE_DEG_PER_DAY: f64 = 12.190_749;
/// Altitude of the Moon's topocentric centre at rise and set at sea level:
/// −34′ refraction and −16′ semi-diameter. See [`moon_rise_set`].
const MOON_RISE_SET_ALTITUDE_DEG: f64 = -0.833_3;
/// Standard horizontal refraction, degrees (34′), at sea-level air density.
const HORIZON_REFRACTION_DEG: f64 = 34.0 / 60.0;

/// Air density at `elevation_m` relative to sea level in the ICAO standard
/// atmosphere (troposphere: T = 288.15 K − 6.5 K/km, P ∝ T^5.25577, ρ ∝ P/T).
/// Clamped to −500 m … 11 km, the range where the linear lapse rate holds.
fn relative_air_density(elevation_m: f64) -> f64 {
    const T0: f64 = 288.15;
    let t = T0 - 0.0065 * elevation_m.clamp(-500.0, 11_000.0);
    (T0 / t).powf(-5.25577) * (T0 / t)
}

/// Centre altitude at which the Moon's upper limb meets the horizon for an
/// observer at `elevation_m`. See [`moon_rise_set`] for the model.
fn moon_rise_set_altitude(elevation_m: f64) -> Angle {
    // Written as the sea-level constant plus a correction so that 0 m is
    // bit-identical to the pre-height −0.8333°.
    let rho = relative_air_density(elevation_m);
    Angle::from_degrees(MOON_RISE_SET_ALTITUDE_DEG + HORIZON_REFRACTION_DEG * (1.0 - rho))
}

/// Periodic terms for lunar longitude (Σl, 1e-6 °) and distance (Σr, 1e-3 km):
/// multiples of (D, M, M′, F) with the two coefficients.
/// Meeus table 47.A, ported from astro-rust `lunar.rs`.
#[rustfmt::skip]
const LR_TERMS: [(i8, i8, i8, i8, i32, i32); 60] = [
    (0, 0, 1, 0, 6_288_774, -20_905_355), (2, 0, -1, 0, 1_274_027, -3_699_111),
    (2, 0, 0, 0, 658_314, -2_955_968),    (0, 0, 2, 0, 213_618, -569_925),
    (0, 1, 0, 0, -185_116, 48_888),       (0, 0, 0, 2, -114_332, -3_149),
    (2, 0, -2, 0, 58_793, 246_158),       (2, -1, -1, 0, 57_066, -152_138),
    (2, 0, 1, 0, 53_322, -170_733),       (2, -1, 0, 0, 45_758, -204_586),
    (0, 1, -1, 0, -40_923, -129_620),     (1, 0, 0, 0, -34_720, 108_743),
    (0, 1, 1, 0, -30_383, 104_755),       (2, 0, 0, -2, 15_327, 10_321),
    (0, 0, 1, 2, -12_528, 0),             (0, 0, 1, -2, 10_980, 79_661),
    (4, 0, -1, 0, 10_675, -34_782),       (0, 0, 3, 0, 10_034, -23_210),
    (4, 0, -2, 0, 8_548, -21_636),        (2, 1, -1, 0, -7_888, 24_208),
    (2, 1, 0, 0, -6_766, 30_824),         (1, 0, -1, 0, -5_163, -8_379),
    (1, 1, 0, 0, 4_987, -16_675),         (2, -1, 1, 0, 4_036, -12_831),
    (2, 0, 2, 0, 3_994, -10_445),         (4, 0, 0, 0, 3_861, -11_650),
    (2, 0, -3, 0, 3_665, 14_403),         (0, 1, -2, 0, -2_689, -7_003),
    (2, 0, -1, 2, -2_602, 0),             (2, -1, -2, 0, 2_390, 10_056),
    (1, 0, 1, 0, -2_348, 6_322),          (2, -2, 0, 0, 2_236, -9_884),
    (0, 1, 2, 0, -2_120, 5_751),          (0, 2, 0, 0, -2_069, 0),
    (2, -2, -1, 0, 2_048, -4_950),        (2, 0, 1, -2, -1_773, 4_130),
    (2, 0, 0, 2, -1_595, 0),              (4, -1, -1, 0, 1_215, -3_958),
    (0, 0, 2, 2, -1_110, 0),              (3, 0, -1, 0, -892, 3_258),
    (2, 1, 1, 0, -810, 2_616),            (4, -1, -2, 0, 759, -1_897),
    (0, 2, -1, 0, -713, -2_117),          (2, 2, -1, 0, -700, 2_354),
    (2, 1, -2, 0, 691, 0),                (2, -1, 0, -2, 596, 0),
    (4, 0, 1, 0, 549, -1_423),            (0, 0, 4, 0, 537, -1_117),
    (4, -1, 0, 0, 520, -1_571),           (1, 0, -2, 0, -487, -1_739),
    (2, 1, 0, -2, -399, 0),               (0, 0, 2, -2, -381, -4_421),
    (1, 1, 1, 0, 351, 0),                 (3, 0, -2, 0, -340, 0),
    (4, 0, -3, 0, 330, 0),                (2, -1, 2, 0, 327, 0),
    (0, 2, 1, 0, -323, 1_165),            (1, 1, -1, 0, 299, 0),
    (2, 0, 3, 0, 294, 0),                 (2, 0, -1, -2, 0, 8_752),
];

/// Periodic terms for lunar latitude (Σb, 1e-6 °). Meeus table 47.B, ported
/// from astro-rust `lunar.rs`.
#[rustfmt::skip]
const B_TERMS: [(i8, i8, i8, i8, i32); 60] = [
    (0, 0, 0, 1, 5_128_122), (0, 0, 1, 1, 280_602),  (0, 0, 1, -1, 277_693),
    (2, 0, 0, -1, 173_237),  (2, 0, -1, 1, 55_413),  (2, 0, -1, -1, 46_271),
    (2, 0, 0, 1, 32_573),    (0, 0, 2, 1, 17_198),   (2, 0, 1, -1, 9_266),
    (0, 0, 2, -1, 8_822),    (2, -1, 0, -1, 8_216),  (2, 0, -2, -1, 4_324),
    (2, 0, 1, 1, 4_200),     (2, 1, 0, -1, -3_359),  (2, -1, -1, 1, 2_463),
    (2, -1, 0, 1, 2_211),    (2, -1, -1, -1, 2_065), (0, 1, -1, -1, -1_870),
    (4, 0, -1, -1, 1_828),   (0, 1, 0, 1, -1_794),   (0, 0, 0, 3, -1_749),
    (0, 1, -1, 1, -1_565),   (1, 0, 0, 1, -1_491),   (0, 1, 1, 1, -1_475),
    (0, 1, 1, -1, -1_410),   (0, 1, 0, -1, -1_344),  (1, 0, 0, -1, -1_335),
    (0, 0, 3, 1, 1_107),     (4, 0, 0, -1, 1_021),   (4, 0, -1, 1, 833),
    (0, 0, 1, -3, 777),      (4, 0, -2, 1, 671),     (2, 0, 0, -3, 607),
    (2, 0, 2, -1, 596),      (2, -1, 1, -1, 491),    (2, 0, -2, 1, -451),
    (0, 0, 3, -1, 439),      (2, 0, 2, 1, 422),      (2, 0, -3, -1, 421),
    (2, 1, -1, 1, -366),     (2, 1, 0, 1, -351),     (4, 0, 0, 1, 331),
    (2, -1, 1, 1, 315),      (2, -2, 0, -1, 302),    (0, 0, 1, 3, -283),
    (2, 1, 1, -1, -229),     (1, 1, 0, -1, 223),     (1, 1, 0, 1, 223),
    (0, 1, -2, -1, -220),    (2, 1, -1, -1, -220),   (1, 0, 1, 1, -185),
    (2, -1, -2, -1, 181),    (0, 1, 2, 1, -177),     (4, 0, -2, -1, 176),
    (4, -1, -1, -1, 166),    (1, 0, 1, -1, -164),    (4, 0, 1, -1, 132),
    (1, 0, -1, -1, -119),    (4, -1, 0, -1, 115),    (2, -2, 0, 1, 107),
];

/// Geocentric ecliptic λ, β (degrees, mean equinox of date) and distance Δ
/// (km) at `at` — Meeus ch. 47.
pub(crate) fn lunar_coords(at: OffsetDateTime) -> (f64, f64, f64) {
    let t = (julian_date(at) - J2000_JD) / 36_525.0;

    // Fundamental arguments (Meeus 47.1–47.6), degrees.
    let l1 = 218.316_447_7 + 481_267.881_234_21 * t - 0.001_578_6 * t * t + t * t * t / 538_841.0
        - t * t * t * t / 65_194_000.0;
    let d = 297.850_192_1 + 445_267.111_403_4 * t - 0.001_881_9 * t * t + t * t * t / 545_868.0
        - t * t * t * t / 113_065_000.0;
    let m = 357.529_109_2 + 35_999.050_290_9 * t - 0.000_153_6 * t * t + t * t * t / 24_490_000.0;
    let m1 = 134.963_396_4 + 477_198.867_505_5 * t + 0.008_741_4 * t * t + t * t * t / 69_699.0
        - t * t * t * t / 14_712_000.0;
    let f = 93.272_095_0 + 483_202.017_523_3 * t - 0.003_653_9 * t * t - t * t * t / 3_526_000.0
        + t * t * t * t / 863_310_000.0;
    let e = 1.0 - 0.002_516 * t - 0.000_007_4 * t * t;

    let a1 = (119.75 + 131.849 * t).to_radians();
    let a2 = (53.09 + 479_264.29 * t).to_radians();
    let a3 = (313.45 + 481_266.484 * t).to_radians();
    let (l1_rad, d, m, m1, f) = (
        l1.to_radians(),
        d.to_radians(),
        m.to_radians(),
        m1.to_radians(),
        f.to_radians(),
    );

    let ecc = |mult: i8| match mult.abs() {
        1 => e,
        2 => e * e,
        _ => 1.0,
    };

    let (mut sum_l, mut sum_r, mut sum_b) = (0.0, 0.0, 0.0);
    for &(td, tm, tm1, tf, cl, cr) in &LR_TERMS {
        let arg = f64::from(td) * d + f64::from(tm) * m + f64::from(tm1) * m1 + f64::from(tf) * f;
        sum_l += f64::from(cl) * ecc(tm) * arg.sin();
        sum_r += f64::from(cr) * ecc(tm) * arg.cos();
    }
    for &(td, tm, tm1, tf, cb) in &B_TERMS {
        let arg = f64::from(td) * d + f64::from(tm) * m + f64::from(tm1) * m1 + f64::from(tf) * f;
        sum_b += f64::from(cb) * ecc(tm) * arg.sin();
    }

    // Additive corrections (Venus, Jupiter, flattening terms).
    sum_l += 3_958.0 * a1.sin() + 1_962.0 * (l1_rad - f).sin() + 318.0 * a2.sin();
    sum_b += -2_235.0 * l1_rad.sin()
        + 382.0 * a3.sin()
        + 175.0 * ((a1 - f).sin() + (a1 + f).sin())
        + 127.0 * (l1_rad - m1).sin()
        - 115.0 * (l1_rad + m1).sin();

    let lambda = (l1 + sum_l / 1e6).rem_euclid(360.0);
    let beta = sum_b / 1e6;
    let delta_km = 385_000.56 + sum_r / 1e3;
    (lambda, beta, delta_km)
}

/// Ecliptic-of-date (λ, β) → equatorial-of-date, via the mean obliquity.
fn ecliptic_to_equatorial(lambda_deg: f64, beta_deg: f64, at: OffsetDateTime) -> Equatorial {
    let (l, b) = (lambda_deg.to_radians(), beta_deg.to_radians());
    let eps = mean_obliquity(at);
    let ra = (l.sin() * eps.cos() - b.tan() * eps.sin()).atan2(l.cos());
    let dec = (b.sin() * eps.cos() + b.cos() * eps.sin() * l.sin())
        .clamp(-1.0, 1.0)
        .asin();
    Equatorial::at_epoch(
        Angle::from_radians(ra).normalized_0_360(),
        Angle::from_radians(dec),
        julian_epoch_of(at),
    )
    .expect("rotation output is in domain by construction")
}

/// Geocentric lunar position (equatorial, epoch of date).
///
/// Truncated ELP-2000/82 (Meeus ch. 47): ~10″ in longitude against the full
/// theory; documented public claim ≤2′ vs AstroPy (which uses a fuller
/// theory; treating UTC as dynamical time contributes ≤ ~40″). For anything
/// site-relative use [`moon_position_topocentric`] — lunar parallax reaches
/// ~61′.
///
/// ```
/// use skymath::moon_position;
/// use time::OffsetDateTime;
///
/// let geocentric = moon_position(OffsetDateTime::now_utc());
/// assert!(geocentric.dec().degrees().abs() <= 90.0);
/// ```
pub fn moon_position(at: OffsetDateTime) -> Equatorial {
    let (lambda, beta, _) = lunar_coords(at);
    ecliptic_to_equatorial(lambda, beta, at)
}

/// Moon–Earth centre distance in kilometres.
///
/// ```
/// use skymath::moon_distance_km;
/// use time::macros::datetime;
///
/// // Meeus example 47.a.
/// let km = moon_distance_km(datetime!(1992-04-12 00:00 UTC));
/// assert!((km - 368_409.7).abs() < 1.0);
/// ```
pub fn moon_distance_km(at: OffsetDateTime) -> f64 {
    lunar_coords(at).2
}

/// Topocentric lunar position for an observer (equatorial, epoch of date) —
/// Meeus ch. 40 parallax correction with WGS-84-flattened site coordinates.
/// The shift from [`moon_position`] (geocentric) can reach ~61′ (the Moon's
/// horizontal parallax).
///
/// ```
/// use skymath::{moon_position, moon_position_topocentric, separation, Location};
/// use time::OffsetDateTime;
///
/// let site = Location::parse("+52 05 32", "+004 18 27", 6.0)?;
/// let now = OffsetDateTime::now_utc();
/// let parallax_shift = separation(moon_position(now), moon_position_topocentric(now, &site));
/// assert!(parallax_shift.arcminutes() <= 62.0);
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn moon_position_topocentric(at: OffsetDateTime, site: &Location) -> Equatorial {
    let (lambda, beta, delta_km) = lunar_coords(at);
    let geocentric = ecliptic_to_equatorial(lambda, beta, at);
    let (ra, dec) = (geocentric.ra().radians(), geocentric.dec().radians());

    // Observer's geocentric coordinates (Meeus ch. 11).
    let phi = site.latitude().radians();
    let u = (0.996_647_19 * phi.tan()).atan();
    let h_frac = site.elevation_m() / 6_378_140.0;
    let rho_sin = 0.996_647_19 * u.sin() + h_frac * phi.sin();
    let rho_cos = u.cos() + h_frac * phi.cos();

    // Equatorial horizontal parallax and local hour angle.
    let sin_pi = 6_378.14 / delta_km;
    let h = (lst(at, site.longitude()) - geocentric.ra())
        .normalized_pm_180()
        .radians();

    // Meeus 40.2 / 40.3.
    let delta_ra = (-rho_cos * sin_pi * h.sin()).atan2(dec.cos() - rho_cos * sin_pi * h.cos());
    let dec_top = ((dec.sin() - rho_sin * sin_pi) * delta_ra.cos())
        .atan2(dec.cos() - rho_cos * sin_pi * h.cos());

    Equatorial::at_epoch(
        Angle::from_radians(ra + delta_ra).normalized_0_360(),
        Angle::from_radians(dec_top),
        julian_epoch_of(at),
    )
    .expect("parallax correction stays in domain")
}

/// Great-circle separation between the topocentric Moon and `target` at an
/// instant. The target is precessed to the epoch of date internally, matching
/// the observer-module semantics.
///
/// ```
/// use skymath::{lunar_separation, Equatorial, Location, ParseMode};
/// use time::OffsetDateTime;
///
/// let m31 = Equatorial::parse_j2000("00:42:44.3", "+41:16:09", ParseMode::Strict)?;
/// let site = Location::parse("+52 05 32", "+004 18 27", 6.0)?;
/// let sep = lunar_separation(m31, OffsetDateTime::now_utc(), &site);
/// assert!((0.0..=180.0).contains(&sep.degrees()));
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn lunar_separation(target: Equatorial, at: OffsetDateTime, site: &Location) -> Angle {
    let target = precess(target, julian_epoch_of(at));
    separation(moon_position_topocentric(at, site), target)
}

/// When the topocentric Moon rises above and sets below `threshold` altitude,
/// around the lunar transit nearest `night_of` (moving-body iteration of the
/// analytic solver; the Moon moves ~13°/day). Matches astroplan within ±3 min.
///
/// `threshold` is the altitude of the Moon's topocentric *centre*. A `threshold`
/// of 0° is the geometric horizon, which is *not* what an almanac calls
/// moonrise (it is 5 to 8 minutes late at rise and early at set at mid
/// latitudes): for displayed rise and set use [`moon_rise_set`]. Use this
/// function for an obstruction floor or any other fixed altitude.
///
/// ```
/// use skymath::{moon_crossings, Angle, CrossingOutcome, Location};
/// use time::OffsetDateTime;
///
/// let site = Location::parse("+52 05 32", "+004 18 27", 6.0)?;
/// // 10° obstruction floor: when the Moon is usable, not when it is on the horizon.
/// match moon_crossings(Angle::from_degrees(10.0), OffsetDateTime::now_utc(), &site) {
///     CrossingOutcome::Crosses { rise, set } => println!("Moon above 10°: {rise} -> {set}"),
///     outcome => println!("{outcome:?}"),
/// }
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn moon_crossings(
    threshold: Angle,
    night_of: OffsetDateTime,
    site: &Location,
) -> CrossingOutcome {
    moving_body_crossings(
        |t| moon_position_topocentric(t, site),
        threshold,
        night_of,
        site,
        0.0,
    )
}

/// When the Moon rises and sets for an observer, around the lunar transit
/// nearest `night_of`: [`moon_crossings`] at the standard horizon altitude of
/// −0.8333° at sea level, adjusted for the site's elevation (see
/// **Observer height**).
///
/// **Convention.** The topocentric *centre* of the Moon is tested against
/// −50′ (−0.8333°): 34′ of standard horizontal refraction plus 16′ for the
/// Moon's apparent semi-diameter, so the result is the moment the *upper limb*
/// appears or disappears, as in an almanac. This is the same −0.8333° the Sun
/// uses (34′ + the Sun's 16′ semi-diameter). Unlike the Sun, the Moon's
/// parallax (up to ~61′) is *not* folded into the constant: it is already in
/// [`moon_position_topocentric`], which is why no `0.7275 π` term appears. The
/// Moon's semi-diameter varies from 14.7′ to 16.7′ with distance and the
/// fixed 16′ ignores that, a worst case of about 1′ of altitude (~5 s of
/// time at mid-latitudes).
///
/// **Observer height.** The site's [`Location::elevation_m`] enters twice.
/// The topocentric position already uses it (Meeus ch. 11). The threshold
/// scales the 34′ of horizontal refraction by the standard-atmosphere air
/// density ρ(h) relative to sea level, the convention of `astronomy-engine`
/// (`SearchRiseSet`, observer on the ground):
///
/// `altitude = −16′ − 34′ · ρ(h)`, with `ρ = (T/T₀)^−4.25577`,
/// `T = 288.15 K − 0.0065 K/m · h`.
///
/// | h (m) | ρ | centre altitude | shift vs sea level | sea-horizon dip |
/// |---|---|---|---|---|
/// | 0 | 1.000 | −0.8333° | 0 | 0 |
/// | 500 | 0.953 | −0.8066° | +1.6′ | 39′ (0.7°) |
/// | 2000 | 0.822 | −0.7322° | +6.1′ | 79′ (1.3°) |
/// | 4200 | 0.655 | −0.6376° | +11.7′ | 114′ (1.9°) |
///
/// The shift moves rise later and set earlier by the altitude difference
/// divided by the Moon's vertical rate (about 0.25°/min at the equator, so
/// 4200 m is roughly 50 s to 1 min at low latitude, more at high latitude).
///
/// **No horizon dip.** The sea-horizon dip, about 1.76′·√h for h in metres
/// (the last column), is *not* applied. It is the dip of a sea horizon seen
/// from a height. An observer on a summit or plateau sees the local terrain at
/// about their own level, which is also what `astronomy-engine`'s
/// `SearchRiseSet` assumes for a ground-level observer (its dip term is zero
/// unless the observer is above the ground). Applying the full dip would move
/// Mauna Kea rise/set by about 8 minutes. A site that looks out over the sea
/// from a cliff needs a dip: pass an explicit threshold to [`moon_crossings`].
/// Refraction aloft also depends on the real temperature profile; the
/// standard lapse rate is assumed, and elevations outside −500 m … 11 km use
/// the nearest bound for the air density. Twilight ([`crate::twilight`]) is
/// geometric (−6°, −12°, −18°) and does not depend on height.
///
/// Checked against `astronomy-engine`'s `SearchRiseSet` (upper limb, 34′
/// refraction, topocentric) within 20 s and against USNO almanac times
/// (whole minutes) at 52.09°N over 10 nights each; a geometric-centre
/// threshold of 0° (see [`moon_crossings`]) is instead 5.5 to 8.7 minutes
/// late at rise and early at set at that latitude. Refraction at the horizon
/// varies with weather by several arcminutes; this is a planning-grade
/// almanac time, not an observation.
///
/// ```
/// use skymath::{moon_rise_set, CrossingOutcome, Location};
/// use time::macros::datetime;
///
/// let site = Location::parse("+52 05 32", "+004 18 27", 6.0)?;
/// let CrossingOutcome::Crosses { rise, set } = moon_rise_set(datetime!(2026-12-22 12:00 UTC), &site)
/// else {
///     unreachable!("the Moon rises and sets at 52°N")
/// };
/// // USNO: rise 13:27 UTC; the set that follows is the next morning.
/// assert!((rise - datetime!(2026-12-22 13:27 UTC)).whole_seconds().abs() < 45);
/// assert!(set > rise);
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn moon_rise_set(night_of: OffsetDateTime, site: &Location) -> CrossingOutcome {
    moon_crossings(moon_rise_set_altitude(site.elevation_m()), night_of, site)
}

/// Geocentric elongation of the Moon from the Sun: the ecliptic-longitude
/// difference λ☾ − λ☉ in [0°, 360°), mean equinox of date. 0° is new, 90°
/// first quarter, 180° full, 270° last quarter; it is *signed*, so unlike
/// [`moon_phase_angle`] it tells waxing (0° to 180°) from waning.
///
/// The Sun term is the apparent longitude (aberration and the Ω nutation term,
/// Meeus ch. 25), the Moon term the mean-equinox ELP longitude of
/// [`moon_position`]; the mixed nutation is at most ~17″. Checked against
/// `astronomy-engine`'s `MoonPhase` within 0.05°.
///
/// ```
/// use skymath::moon_elongation;
/// use time::macros::datetime;
///
/// // Full Moon 2026-12-24 01:28 UTC (USNO).
/// let e = moon_elongation(datetime!(2026-12-24 01:28 UTC)).degrees();
/// assert!((e - 180.0).abs() < 0.5);
/// ```
pub fn moon_elongation(at: OffsetDateTime) -> Angle {
    let (moon_lambda, _, _) = lunar_coords(at);
    let (sun_lambda, _, _) = solar_coords(at);
    Angle::from_degrees((moon_lambda - sun_lambda).rem_euclid(360.0))
}

/// Days from full Moon: the Moon's phase angle mapped linearly to time by the
/// mean synodic rate, so it is 0 at full and about 14.77 at new, never
/// negative and not signed for waxing or waning. This is the `d` that
/// [`moon_avoidance_lorentzian`] uses.
///
/// The map is a mean-motion approximation: against clock time the true age
/// differs by up to roughly ±0.6 day.
///
/// ```
/// use skymath::moon_age_from_full_days;
/// use time::macros::datetime;
///
/// let d = moon_age_from_full_days(datetime!(2026-12-24 01:28 UTC));
/// // Full Moon (USNO 01:28 UTC): within a day of the mean-rate map's zero.
/// assert!(d < 1.0);
/// ```
pub fn moon_age_from_full_days(at: OffsetDateTime) -> f64 {
    moon_phase_angle(at).degrees().abs() / SYNODIC_RATE_DEG_PER_DAY
}

/// [`moon_avoidance_lorentzian`] at a given age instead of an instant:
///
/// `S(d) = separation_at_full / (1 + (d / half_width_days)²)`
///
/// with `d` in days from full Moon (see [`moon_age_from_full_days`]). A
/// negative age is treated as its absolute value; a non-positive
/// `half_width_days` never divides by zero.
///
/// ```
/// use skymath::{moon_avoidance_lorentzian_at_age, Angle};
///
/// let full = Angle::from_degrees(60.0);
/// assert!((moon_avoidance_lorentzian_at_age(full, 7.0, 0.0).degrees() - 60.0).abs() < 1e-12);
/// assert!((moon_avoidance_lorentzian_at_age(full, 7.0, 7.0).degrees() - 30.0).abs() < 1e-12);
/// ```
pub fn moon_avoidance_lorentzian_at_age(
    separation_at_full: Angle,
    half_width_days: f64,
    age_days: f64,
) -> Angle {
    let h = half_width_days.max(f64::MIN_POSITIVE);
    separation_at_full / (1.0 + (age_days.abs() / h).powi(2))
}

/// The named phase of the Moon: eight 45° sectors of [`moon_elongation`],
/// each centred on its principal phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MoonPhase {
    /// Elongation within 22.5° of 0°.
    New,
    /// 22.5° to 67.5°.
    WaxingCrescent,
    /// 67.5° to 112.5°.
    FirstQuarter,
    /// 112.5° to 157.5°.
    WaxingGibbous,
    /// 157.5° to 202.5°.
    Full,
    /// 202.5° to 247.5°.
    WaningGibbous,
    /// 247.5° to 292.5°.
    LastQuarter,
    /// 292.5° to 337.5°.
    WaningCrescent,
}

impl MoonPhase {
    /// The sector containing `elongation` (any angle; it is wrapped to
    /// [0°, 360°)). Lower bounds are inclusive: exactly 22.5° is
    /// [`WaxingCrescent`](Self::WaxingCrescent).
    ///
    /// ```
    /// use skymath::{Angle, MoonPhase};
    ///
    /// assert_eq!(MoonPhase::from_elongation(Angle::from_degrees(90.0)), MoonPhase::FirstQuarter);
    /// assert_eq!(MoonPhase::from_elongation(Angle::from_degrees(-10.0)), MoonPhase::New);
    /// ```
    #[must_use]
    pub fn from_elongation(elongation: Angle) -> Self {
        let sector = ((elongation.degrees().rem_euclid(360.0) + 22.5) / 45.0).floor() as usize % 8;
        match sector {
            0 => Self::New,
            1 => Self::WaxingCrescent,
            2 => Self::FirstQuarter,
            3 => Self::WaxingGibbous,
            4 => Self::Full,
            5 => Self::WaningGibbous,
            6 => Self::LastQuarter,
            _ => Self::WaningCrescent,
        }
    }
}

/// The named phase of the Moon at `at`: [`MoonPhase::from_elongation`] of
/// [`moon_elongation`].
///
/// ```
/// use skymath::{moon_phase, MoonPhase};
/// use time::macros::datetime;
///
/// assert_eq!(moon_phase(datetime!(2026-12-24 01:28 UTC)), MoonPhase::Full);
/// ```
pub fn moon_phase(at: OffsetDateTime) -> MoonPhase {
    MoonPhase::from_elongation(moon_elongation(at))
}

/// The Moon's phase angle `i` (Sun–Moon–Earth angle, Meeus ch. 48 exact
/// form): 0° at full Moon, 180° at new. Feeds [`moon_illumination`] and
/// [`moon_avoidance_lorentzian`].
///
/// ```
/// use skymath::moon_phase_angle;
/// use time::macros::datetime;
///
/// // Meeus example 48.a.
/// let i = moon_phase_angle(datetime!(1992-04-12 00:00 UTC)).degrees();
/// assert!((i - 69.0756).abs() < 0.05);
/// ```
pub fn moon_phase_angle(at: OffsetDateTime) -> Angle {
    let (_, sun_r_au, _) = solar_coords(at);
    let r = sun_r_au * KM_PER_AU;
    let (lambda, beta, delta) = lunar_coords(at);
    // Geocentric elongation between the apparent Sun and Moon.
    let psi = separation(
        crate::sun::sun_position(at),
        ecliptic_to_equatorial(lambda, beta, at),
    )
    .radians();
    Angle::from_radians((r * psi.sin()).atan2(delta - r * psi.cos()))
}

/// Illuminated fraction of the Moon's disk, `k = (1 + cos i) / 2` ∈ [0, 1],
/// derived from [`moon_phase_angle`].
///
/// ```
/// use skymath::moon_illumination;
/// use time::macros::datetime;
///
/// // Meeus example 48.a.
/// let k = moon_illumination(datetime!(1992-04-12 00:00 UTC));
/// assert!((k - 0.6786).abs() < 0.005);
/// ```
pub fn moon_illumination(at: OffsetDateTime) -> f64 {
    (1.0 + moon_phase_angle(at).radians().cos()) / 2.0
}

/// The classic moon-avoidance Lorentzian (ACP/Berry): the required minimum
/// target–Moon separation at `at`, largest at full Moon and relaxing with
/// lunar age:
///
/// `S(d) = separation_at_full / (1 + (d / half_width_days)²)`
///
/// where `d` is the time from full Moon in days, derived from the phase angle
/// via the mean synodic rate. At full Moon it returns `separation_at_full`;
/// `half_width_days` from full it returns half of it.
///
/// ```
/// use skymath::{moon_avoidance_lorentzian, Angle};
/// use time::OffsetDateTime;
///
/// let min_separation =
///     moon_avoidance_lorentzian(Angle::from_degrees(60.0), 7.0, OffsetDateTime::now_utc());
/// assert!((0.0..=60.0).contains(&min_separation.degrees()));
/// ```
pub fn moon_avoidance_lorentzian(
    separation_at_full: Angle,
    half_width_days: f64,
    at: OffsetDateTime,
) -> Angle {
    moon_avoidance_lorentzian_at_age(
        separation_at_full,
        half_width_days,
        moon_age_from_full_days(at),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::time::macros::datetime;

    #[test]
    fn rise_set_altitude_by_height_matches_the_documented_table() {
        for (h, alt) in [
            (0.0, -0.8333),
            (500.0, -0.8066),
            (2000.0, -0.7322),
            (4200.0, -0.6376),
        ] {
            let got = moon_rise_set_altitude(h).degrees();
            assert!((got - alt).abs() < 5e-5, "{h} m: {got}");
        }
        assert_eq!(moon_rise_set_altitude(0.0).degrees(), -0.8333);
    }

    #[test]
    fn meeus_47a_lunar_position() {
        // Meeus example 47.a — 1992-04-12T00:00 TD (same numeric JD fed as
        // UTC, so the comparison pins the series itself, not ΔT):
        // λ = 133.162655°, β = −3.229126°, Δ = 368409.7 km.
        let (lambda, beta, delta) = lunar_coords(datetime!(1992-04-12 00:00 UTC));
        assert!((lambda - 133.162_655).abs() * 3600.0 < 1.0, "λ = {lambda}");
        assert!((beta + 3.229_126).abs() * 3600.0 < 1.0, "β = {beta}");
        assert!((delta - 368_409.7).abs() < 1.0, "Δ = {delta}");
        // Horizontal parallax π = 0.991990°.
        let pi = (6_378.14 / delta).asin().to_degrees();
        assert!((pi - 0.991_990).abs() < 1e-5, "π = {pi}");
    }

    #[test]
    fn topocentric_parallax_has_the_expected_magnitude() {
        // For a mid-latitude site with the Moon well above the horizon the
        // topocentric shift is a large fraction of the ~57′ mean horizontal
        // parallax — and never exceeds it.
        let site =
            Location::new(Angle::from_degrees(52.155), Angle::from_degrees(4.485), 6.0).unwrap();
        let at = datetime!(2026-07-11 22:00 UTC);
        let shift = separation(moon_position(at), moon_position_topocentric(at, &site));
        assert!(
            (10.0..62.0).contains(&shift.arcminutes()),
            "parallax shift {}′",
            shift.arcminutes()
        );
    }

    #[test]
    fn meeus_48a_illumination() {
        // Meeus example 48.a — 1992-04-12T00:00 TD: i = 69.0756°, k = 0.6786.
        let at = datetime!(1992-04-12 00:00 UTC);
        let i = moon_phase_angle(at).degrees();
        assert!((i - 69.075_6).abs() < 0.05, "i = {i}");
        let k = moon_illumination(at);
        assert!((k - 0.678_6).abs() < 0.005, "k = {k}");
    }

    #[test]
    fn age_and_lorentzian_at_age_agree_with_the_instant_form() {
        let at = datetime!(2026-07-11 22:00 UTC);
        let s = Angle::from_degrees(60.0);
        let age = moon_age_from_full_days(at);
        assert!((0.0..14.8).contains(&age), "{age}");
        let direct = moon_avoidance_lorentzian(s, 7.0, at).degrees();
        assert!((moon_avoidance_lorentzian_at_age(s, 7.0, age).degrees() - direct).abs() < 1e-12);
        // Sign of the age does not matter; zero half-width is finite.
        assert_eq!(
            moon_avoidance_lorentzian_at_age(s, 7.0, -3.0),
            moon_avoidance_lorentzian_at_age(s, 7.0, 3.0)
        );
        assert!(moon_avoidance_lorentzian_at_age(s, 0.0, 1.0)
            .degrees()
            .is_finite());
        // Around the December 2026 new Moon the age nears, and cannot pass,
        // half a synodic month (29.530589 / 2 = 14.7653); the phase angle
        // stays a little under 180° because the Moon is off the ecliptic.
        let newest = (0..96)
            .map(|h| {
                moon_age_from_full_days(
                    datetime!(2026-12-08 12:00 UTC) + ::time::Duration::hours(h),
                )
            })
            .fold(0.0, f64::max);
        assert!((14.0..=14.7653).contains(&newest), "{newest}");
    }

    #[test]
    fn lorentzian_at_age_golden_values() {
        // Independent numbers (d / (1 + (a / w)^2), rounded to 0.1°) for the
        // LRGB 120°/14 d and Ha/SII 60°/7 d defaults at five ages: full, 3.7,
        // 7.4 (quarter), 11.1 and 14.77 d (new).
        let rows: [(f64, f64, [f64; 5]); 2] = [
            (120.0, 14.0, [120.0, 112.2, 93.8, 73.7, 56.8]),
            (60.0, 7.0, [60.0, 46.9, 28.3, 17.1, 11.0]),
        ];
        for (full, width, expected) in rows {
            for (age, want) in [0.0, 3.7, 7.4, 11.1, 14.765_294_5]
                .into_iter()
                .zip(expected)
            {
                let got = moon_avoidance_lorentzian_at_age(Angle::from_degrees(full), width, age)
                    .degrees();
                assert!(
                    (got - want).abs() < 0.05,
                    "{full}/{width} at {age} d: {got} vs {want}"
                );
            }
        }
    }

    #[test]
    fn phase_sectors_cover_the_circle_with_inclusive_lower_bounds() {
        let at = |d: f64| MoonPhase::from_elongation(Angle::from_degrees(d));
        assert_eq!(at(0.0), MoonPhase::New);
        assert_eq!(at(22.4), MoonPhase::New);
        assert_eq!(at(22.5), MoonPhase::WaxingCrescent);
        assert_eq!(at(157.4), MoonPhase::WaxingGibbous);
        assert_eq!(at(157.5), MoonPhase::Full);
        assert_eq!(at(270.0), MoonPhase::LastQuarter);
        assert_eq!(at(337.5), MoonPhase::New);
        assert_eq!(at(337.4), MoonPhase::WaningCrescent);
        assert_eq!(at(-90.0), MoonPhase::LastQuarter);
        assert_eq!(at(450.0), MoonPhase::FirstQuarter);
    }

    #[test]
    fn avoidance_lorentzian_shape() {
        let at = datetime!(2026-07-11 22:00 UTC);
        let s = Angle::from_degrees(60.0);
        let d = moon_phase_angle(at).degrees().abs() / SYNODIC_RATE_DEG_PER_DAY;
        // Evaluated at the current instant the formula must equal the closed
        // form exactly.
        let expect = 60.0 / (1.0 + (d / 7.0_f64).powi(2));
        assert!((moon_avoidance_lorentzian(s, 7.0, at).degrees() - expect).abs() < 1e-9);
        // Degenerate half-width never divides by zero.
        assert!(moon_avoidance_lorentzian(s, 0.0, at).degrees() >= 0.0);
    }
}
