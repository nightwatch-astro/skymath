// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Moon-over-sky photon ratio for a set of passbands.
//!
//! Physics only: no penalty class, threshold, grade or site policy lives here.
//! The caller supplies the geometry, the sky darkness (SQM) and the
//! passbands as `(centre_nm, fwhm_nm)` pairs, and gets back how many Moon
//! photons arrive per dark-sky photon. The sky-limited exposure multiplier
//! is `1 + ratio`.
//!
//! # Model ("K&S-lite per band")
//!
//! The V-band scattered-moonlight brightness is Krisciunas and Schaefer 1991
//! (PASP 103, 1033): `B = f(ρ) I*(α) 10^(-0.4 k X(Zm)) (1 - 10^(-0.4 k X(Z)))`.
//! It is scaled to other wavelengths with a Rayleigh and a Mie scattering
//! term (exponents relative to 551 nm), a 5772 K solar photon spectrum, a
//! phase-dependent lunar albedo slope and a per-wavelength Moon-path
//! extinction. Constants and their sources are on [`SkyParams`] and the
//! `pub const`s below. Accuracy: K&S is within about 0.2 mag rms of V
//! observations at separations ≥ 25°, Moon altitude ≥ 10°, and 0 to 4.6 days
//! from full (Winkler 2022, arXiv:2205.07773); it is not validated closer than
//! about 10° to the Moon.
//!
//! The dark sky is a continuum set by the SQM (V band) with a relative colour
//! table, plus the 655.36 nm OH cluster as one line of fixed equivalent
//! width. The Moon spectrum carries the H-alpha Fraunhofer line.
//! Passbands are merged and integrated in steps of about
//! [`INTEGRATION_STEP_NM`].
//!
//! shortcut: the OI 630.0 and Na D airglow lines are not modelled, because
//! their reference values could not be sourced consistently; add them when a
//! sourced line list is available.

use crate::error::{Error, Result};

/// Photon rate of a V = 0 source, photons/s/m²/nm (Bessell 1998).
pub const V_ZERO_POINT_PHOTONS: f64 = 1.005e8;
/// Reference wavelength of the V band in nm.
pub const V_REFERENCE_NM: f64 = 551.0;
/// Target step of the passband integration, nm.
pub const INTEGRATION_STEP_NM: f64 = 5.0;
/// Hα Fraunhofer line centre, nm.
pub const HALPHA_NM: f64 = 656.28;
/// Hα Fraunhofer equivalent width in the Moon spectrum, nm. Measured 0.26 nm
/// (0.25 to 0.28) on a moonlit ESO X-Shooter spectrum; SkyCalc dip 0.23 nm.
pub const HALPHA_FRAUNHOFER_EW_NM: f64 = 0.25;
/// Strongest line of the OH airglow cluster near Hα, nm (UVES sky atlas,
/// Hanuschik 2003, A&A 407, 1157).
pub const OH_CLUSTER_NM: f64 = 655.363;
/// Equivalent width of the OH cluster against the V-level dark continuum, nm
/// (ESO SkyCalc, Paranal, new Moon, solar flux 130; Noll et al. 2012).
pub const OH_CLUSTER_EW_NM: f64 = 1.2;

/// Moon-path extinction `k(λ)` in mag per airmass: (nm, k). Paranal values
/// from ESO SkyCalc transmission; linear between points, flat outside.
pub const MOON_PATH_EXTINCTION: [(f64, f64); 6] = [
    (440.0, 0.238),
    (500.7, 0.160),
    (551.0, 0.135),
    (641.0, 0.093),
    (656.3, 0.082),
    (672.4, 0.070),
];

/// Dark-sky continuum relative to the V-level density: (nm, factor). The 500.7
/// nm value (0.57 of V) is a SkyCalc model value and is unverified; the red
/// points follow the SkyCalc continuum (167 at 600, 149 at 656 and 672, 160
/// at 713 ph/s/m²/µm/arcsec²) scaled to 1.0 at 656 nm. Linear between points,
/// flat outside.
pub const DARK_CONTINUUM_RELATIVE: [(f64, f64); 6] = [
    (500.7, 0.57),
    (551.0, 1.0),
    (600.0, 1.12),
    (656.3, 1.0),
    (672.4, 1.0),
    (713.0, 1.07),
];

/// Geometry of one Moon and target pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoonGeometry {
    /// Moon to target angular separation ρ, degrees.
    pub separation_deg: f64,
    /// Lunar phase angle α, degrees (0 at full Moon; see
    /// [`moon_phase_angle`](crate::moon_phase_angle)).
    pub phase_angle_deg: f64,
    /// Moon zenith distance, degrees, 0 to 90.
    pub moon_zenith_deg: f64,
    /// Target zenith distance, degrees, 0 to 90.
    pub target_zenith_deg: f64,
}

/// Tunable constants of the model. [`SkyParams::default`] holds the cited
/// values; every field is public so a caller can sweep one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyParams {
    /// Rayleigh scattering exponent relative to 551 nm (4.0 to 4.05; Noll
    /// 2012 eq. 3, Winkler 2022 eq. 13).
    pub rayleigh_exponent: f64,
    /// Mie scattering exponent relative to 551 nm (1.3; range 0.8 to 2.0,
    /// Paranal 1.38 ± 0.06, Patat et al. 2011).
    pub mie_exponent: f64,
    /// Solar photon temperature in K, a shape proxy for the solar spectrum.
    pub solar_temperature_k: f64,
    /// Lunar albedo exponent at full Moon; the slope grows with phase angle
    /// (Coughlin, Stubbs and Claver 2016, Table 2).
    pub albedo_exponent_full: f64,
    /// Added albedo exponent at a phase angle of 90° or more.
    pub albedo_exponent_gain_at_90: f64,
    /// Extinction in V on the target path, mag per airmass (K&S 1991 use
    /// 0.14; SkyCalc Paranal 0.135).
    pub target_path_extinction_v: f64,
    /// Add the opposition surge `-0.35 mag exp(-α/6°)` to the Moon. Off by
    /// default: SAAO supports it, DECam and BASS do not.
    pub opposition_surge: bool,
}

impl Default for SkyParams {
    fn default() -> Self {
        Self {
            rayleigh_exponent: 4.0,
            mie_exponent: 1.3,
            solar_temperature_k: 5772.0,
            albedo_exponent_full: 0.90,
            albedo_exponent_gain_at_90: 0.30,
            target_path_extinction_v: 0.135,
            opposition_surge: false,
        }
    }
}

fn out_of_range(what: &'static str, value: f64) -> Error {
    Error::OutOfRange { what, value }
}

fn check_geometry(g: &MoonGeometry) -> Result<()> {
    let finite = |what, v: f64| {
        if v.is_finite() {
            Ok(())
        } else {
            Err(out_of_range(what, v))
        }
    };
    finite("separation", g.separation_deg)?;
    finite("phase angle", g.phase_angle_deg)?;
    for (what, z) in [
        ("Moon zenith distance", g.moon_zenith_deg),
        ("target zenith distance", g.target_zenith_deg),
    ] {
        if !(0.0..=90.0).contains(&z) {
            return Err(out_of_range(what, z));
        }
    }
    Ok(())
}

fn interpolate(table: &[(f64, f64)], x: f64) -> f64 {
    let (first, last) = (table[0], table[table.len() - 1]);
    if x <= first.0 {
        return first.1;
    }
    for w in table.windows(2) {
        if x <= w[1].0 {
            return w[0].1 + (w[1].1 - w[0].1) * (x - w[0].0) / (w[1].0 - w[0].0);
        }
    }
    last.1
}

/// Airmass `X(Z) = (1 - 0.96 sin² Z)^-0.5` of K&S 1991.
fn airmass_ks(zenith_deg: f64) -> f64 {
    let s = zenith_deg.to_radians().sin();
    (1.0 - 0.96 * s * s).powf(-0.5)
}

/// Solar photon spectrum shape (Planck, photons) at `lambda_nm`.
fn solar_photons(lambda_nm: f64, temperature_k: f64) -> f64 {
    const HC_OVER_K: f64 = 1.438_776_877e-2; // m K
    let l = lambda_nm * 1e-9;
    l.powi(-4) / ((HC_OVER_K / (l * temperature_k)).exp() - 1.0)
}

/// K&S scattering function `f(ρ)` split into its Rayleigh and Mie parts.
fn scatter_terms(separation_deg: f64) -> (f64, f64) {
    let c2 = separation_deg.to_radians().cos().powi(2);
    (
        10f64.powf(5.36) * (1.06 + c2),
        10f64.powf(6.15 - separation_deg / 40.0),
    )
}

/// K&S phase term `I*(α)`.
fn phase_term(alpha_deg: f64) -> f64 {
    let a = alpha_deg.abs();
    10f64.powf(-0.4 * (3.84 + 0.026 * a + 4e-9 * a.powi(4)))
}

/// Target-path factor `1 - 10^(-0.4 k X(Z))` at V.
fn target_path(g: &MoonGeometry, p: &SkyParams) -> f64 {
    1.0 - 10f64.powf(-0.4 * p.target_path_extinction_v * airmass_ks(g.target_zenith_deg))
}

/// Moon sky brightness in V, mag/arcsec² (Vega), by the K&S 1991 model.
///
/// # Errors
/// [`Error::OutOfRange`] for a non-finite angle or a zenith distance outside
/// `[0, 90]` degrees.
pub fn moon_v_magnitude(geometry: &MoonGeometry, params: &SkyParams) -> Result<f64> {
    check_geometry(geometry)?;
    Ok(moon_v_unchecked(geometry, params))
}

fn moon_v_unchecked(g: &MoonGeometry, p: &SkyParams) -> f64 {
    let (rayleigh, mie) = scatter_terms(g.separation_deg);
    let kv = p.target_path_extinction_v;
    let b_nl = (rayleigh + mie)
        * phase_term(g.phase_angle_deg)
        * 10f64.powf(-0.4 * kv * airmass_ks(g.moon_zenith_deg))
        * target_path(g, p);
    let v = (20.7233 - (b_nl / 34.08).ln()) / 0.921_04;
    if p.opposition_surge {
        v - 0.35 * (-g.phase_angle_deg.abs() / 6.0).exp()
    } else {
        v
    }
}

fn moon_density(lambda_nm: f64, g: &MoonGeometry, p: &SkyParams) -> f64 {
    let (rayleigh, mie) = scatter_terms(g.separation_deg);
    let ratio = V_REFERENCE_NM / lambda_nm;
    let scatter = rayleigh * ratio.powf(p.rayleigh_exponent) + mie * ratio.powf(p.mie_exponent);
    let albedo = p.albedo_exponent_full
        + p.albedo_exponent_gain_at_90 * g.phase_angle_deg.abs().min(90.0) / 90.0;
    let path = |k: f64| 10f64.powf(-0.4 * k * airmass_ks(g.moon_zenith_deg)) * target_path(g, p);
    let spectrum = scatter
        * path(interpolate(&MOON_PATH_EXTINCTION, lambda_nm))
        * solar_photons(lambda_nm, p.solar_temperature_k)
        * (lambda_nm / V_REFERENCE_NM).powf(albedo);
    // The K&S V magnitude fixes the scale: at 551 nm the spectrum equals the
    // reference below, so the density there is exactly the V photon rate.
    let reference = (rayleigh + mie)
        * path(p.target_path_extinction_v)
        * solar_photons(V_REFERENCE_NM, p.solar_temperature_k);
    V_ZERO_POINT_PHOTONS * 10f64.powf(-0.4 * moon_v_unchecked(g, p)) * spectrum / reference
}

fn dark_density(lambda_nm: f64, sqm: f64) -> f64 {
    V_ZERO_POINT_PHOTONS * 10f64.powf(-0.4 * sqm) * interpolate(&DARK_CONTINUUM_RELATIVE, lambda_nm)
}

/// Scattered moonlight at `lambda_nm`, photons/s/m²/nm/arcsec², continuum
/// only (no Fraunhofer line).
///
/// # Errors
/// [`Error::OutOfRange`] for a non-positive or non-finite wavelength, a
/// non-finite angle or a zenith distance outside `[0, 90]` degrees.
pub fn moon_photons(lambda_nm: f64, geometry: &MoonGeometry, params: &SkyParams) -> Result<f64> {
    check_geometry(geometry)?;
    check_lambda(lambda_nm)?;
    Ok(moon_density(lambda_nm, geometry, params))
}

/// Dark-sky continuum at `lambda_nm` for a V-band sky brightness `sqm`
/// (mag/arcsec²), photons/s/m²/nm/arcsec². Airglow lines are not included;
/// [`passband_moon_to_sky`] adds them to the integral.
///
/// # Errors
/// [`Error::OutOfRange`] for a non-positive or non-finite wavelength or a
/// non-finite `sqm`.
pub fn dark_sky_photons(lambda_nm: f64, sqm: f64) -> Result<f64> {
    check_lambda(lambda_nm)?;
    check_sqm(sqm)?;
    Ok(dark_density(lambda_nm, sqm))
}

fn check_lambda(lambda_nm: f64) -> Result<()> {
    if lambda_nm.is_finite() && lambda_nm > 0.0 {
        Ok(())
    } else {
        Err(out_of_range("wavelength", lambda_nm))
    }
}

fn check_sqm(sqm: f64) -> Result<()> {
    if sqm.is_finite() {
        Ok(())
    } else {
        Err(out_of_range("sky brightness", sqm))
    }
}

/// Merge `(centre, fwhm)` passbands into sorted, disjoint `(lo, hi)` intervals.
fn merged_intervals(passbands: &[(f64, f64)]) -> Result<Vec<(f64, f64)>> {
    if passbands.is_empty() {
        return Err(out_of_range("passband count", 0.0));
    }
    let mut edges = Vec::with_capacity(passbands.len());
    for &(centre, fwhm) in passbands {
        check_lambda(centre)?;
        if !(fwhm.is_finite() && fwhm > 0.0) {
            return Err(out_of_range("passband width", fwhm));
        }
        edges.push((centre - fwhm / 2.0, centre + fwhm / 2.0));
    }
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(edges.len());
    for (lo, hi) in edges {
        match merged.last_mut() {
            Some(last) if lo <= last.1 => last.1 = last.1.max(hi),
            _ => merged.push((lo, hi)),
        }
    }
    Ok(merged)
}

/// Moon-over-sky photon ratio for the merged passbands.
///
/// `passbands` are `(centre_nm, fwhm_nm)` pairs; overlapping ones are merged
/// so no photon is counted twice. Both spectra are integrated in steps of
/// about [`INTEGRATION_STEP_NM`], the H-alpha Fraunhofer line is removed from
/// the Moon where the passband covers it, and the OH cluster is added to the
/// dark sky where the passband covers it. The sky-limited exposure multiplier
/// is `1 + ratio`. `sqm` is the V-band sky brightness in mag/arcsec².
///
/// # Errors
/// [`Error::OutOfRange`] for an empty passband list, a non-positive centre or
/// width, a non-finite `sqm` or angle, or a zenith distance outside
/// `[0, 90]` degrees.
pub fn passband_moon_to_sky(
    passbands: &[(f64, f64)],
    geometry: &MoonGeometry,
    sqm: f64,
    params: &SkyParams,
) -> Result<f64> {
    check_geometry(geometry)?;
    check_sqm(sqm)?;
    let (mut moon, mut sky) = (0.0, 0.0);
    for (lo, hi) in merged_intervals(passbands)? {
        let steps = ((hi - lo) / INTEGRATION_STEP_NM).ceil().max(1.0);
        let dl = (hi - lo) / steps;
        for i in 0..steps as usize {
            let l = lo + dl * (i as f64 + 0.5);
            moon += moon_density(l, geometry, params) * dl;
            sky += dark_density(l, sqm) * dl;
        }
        if (lo..=hi).contains(&HALPHA_NM) {
            moon -= HALPHA_FRAUNHOFER_EW_NM * moon_density(HALPHA_NM, geometry, params);
        }
        if (lo..=hi).contains(&OH_CLUSTER_NM) {
            sky += OH_CLUSTER_EW_NM * dark_density(OH_CLUSTER_NM, sqm);
        }
    }
    Ok(moon / sky)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo(rho: f64, days_from_full: f64) -> MoonGeometry {
        MoonGeometry {
            separation_deg: rho,
            phase_angle_deg: 12.19 * days_from_full,
            moon_zenith_deg: 45.0,
            target_zenith_deg: 45.0,
        }
    }

    fn multiplier(bands: &[(f64, f64)], rho: f64, days: f64, sqm: f64) -> f64 {
        1.0 + passband_moon_to_sky(bands, &geo(rho, days), sqm, &SkyParams::default()).unwrap()
    }

    const HA_7: [(f64, f64); 1] = [(656.28, 7.0)];

    /// Golden rows of the PlateVault spec 047 data model (surge off, Moon and
    /// target at 45° altitude). The spec tolerance is ±15 %; this pins 5 %.
    /// (case, bands, rho, days, sqm, expected M)
    #[allow(clippy::type_complexity)]
    fn golden() -> Vec<(&'static str, Vec<(f64, f64)>, f64, f64, f64, f64)> {
        vec![
            ("Crab Ha7 full 21.0", HA_7.to_vec(), 12.0, 0.0, 21.0, 25.87),
            ("Crab Ha7 full 19.9", HA_7.to_vec(), 12.0, 0.0, 19.9, 10.03),
            ("Crab Ha7 3.7d 21.0", HA_7.to_vec(), 12.0, 3.7, 21.0, 9.32),
            ("Crab Ha7 3.7d 19.9", HA_7.to_vec(), 12.0, 3.7, 19.9, 4.02),
            ("Crab Ha7 7.4d 21.0", HA_7.to_vec(), 12.0, 7.4, 21.0, 3.25),
            ("Crab Ha7 7.4d 19.9", HA_7.to_vec(), 12.0, 7.4, 19.9, 1.82),
            ("Ha7 30deg 3.7d 21.0", HA_7.to_vec(), 30.0, 3.7, 21.0, 5.26),
            (
                "Ha3 30deg 3.7d 19.9",
                vec![(656.28, 3.0)],
                30.0,
                3.7,
                19.9,
                2.23,
            ),
            (
                "Ha12 60deg 7.4d 21.0",
                vec![(656.28, 12.0)],
                60.0,
                7.4,
                21.0,
                1.57,
            ),
        ]
    }

    #[test]
    fn golden_rows_match_the_spec_within_five_percent() {
        for (name, bands, rho, days, sqm, expected) in golden() {
            let m = multiplier(&bands, rho, days, sqm);
            assert!(
                (m / expected - 1.0).abs() < 0.05,
                "{name}: got {m:.3}, spec {expected}"
            );
        }
    }

    #[test]
    fn unverified_oiii_row_is_within_the_spec_tolerance() {
        // Marked unverified in the spec (OIII dark sky 0.57 of V): ±15 % only.
        let m = multiplier(&[(500.7, 7.0)], 12.0, 0.0, 21.0);
        assert!((m / 64.69 - 1.0).abs() < 0.15, "got {m:.2}");
    }

    /// K&S V-magnitude table: 5 separations at full Moon, 5 ages at 60°.
    /// Values from the K&S 1991 formula with k = 0.135, Moon and target at
    /// 45° zenith distance, computed independently in Python.
    #[test]
    fn ks_v_magnitude_table() {
        let p = SkyParams::default();
        let by_sep = [
            (10.0, 17.109),
            (30.0, 17.801),
            (60.0, 18.515),
            (90.0, 18.861),
            (120.0, 18.661),
        ];
        for (rho, expected) in by_sep {
            let v = moon_v_magnitude(&geo(rho, 0.0), &p).unwrap();
            assert!(
                (v - expected).abs() < 0.05,
                "rho {rho}: {v:.3} vs {expected}"
            );
        }
        let by_age = [
            (0.0, 18.515),
            (1.0, 18.832),
            (2.0, 19.151),
            (3.7, 19.705),
            (7.4, 21.125),
        ];
        for (days, expected) in by_age {
            let v = moon_v_magnitude(&geo(60.0, days), &p).unwrap();
            assert!(
                (v - expected).abs() < 0.05,
                "age {days}: {v:.3} vs {expected}"
            );
        }
    }

    #[test]
    fn ratio_falls_monotonically_with_age_and_rises_with_darker_sky() {
        let mut last = f64::INFINITY;
        for tenth in 0..=148 {
            let r = passband_moon_to_sky(
                &HA_7,
                &geo(40.0, f64::from(tenth) / 10.0),
                21.0,
                &SkyParams::default(),
            )
            .unwrap();
            assert!(r < last, "not monotone at {tenth}");
            last = r;
        }
        let dark = multiplier(&HA_7, 40.0, 3.7, 21.5);
        let bright = multiplier(&HA_7, 40.0, 3.7, 19.5);
        assert!(dark > bright);
    }

    #[test]
    fn overlapping_passbands_merge_and_do_not_double_count() {
        let p = SkyParams::default();
        let g = geo(40.0, 3.7);
        let one = passband_moon_to_sky(&[(656.28, 10.0)], &g, 21.0, &p).unwrap();
        let two = passband_moon_to_sky(&[(656.28, 10.0), (656.28, 10.0)], &g, 21.0, &p).unwrap();
        assert!((one - two).abs() < 1e-12);
    }

    #[test]
    fn fraunhofer_line_and_oh_cluster_are_applied_only_inside_the_passband() {
        let g = geo(30.0, 3.7);
        let p = SkyParams::default();
        // Same width, one passband around Hα, one just above it: the ratio
        // differs by more than the continuum slope alone explains.
        let on = passband_moon_to_sky(&[(656.28, 3.0)], &g, 21.0, &p).unwrap();
        let line_free = passband_moon_to_sky(&[(662.0, 3.0)], &g, 21.0, &p).unwrap();
        assert!(on < line_free * 0.8);
    }

    #[test]
    fn rejects_bad_input() {
        let p = SkyParams::default();
        let g = geo(30.0, 1.0);
        assert!(passband_moon_to_sky(&[], &g, 21.0, &p).is_err());
        assert!(passband_moon_to_sky(&[(656.28, 0.0)], &g, 21.0, &p).is_err());
        assert!(passband_moon_to_sky(&HA_7, &g, f64::NAN, &p).is_err());
        let below = MoonGeometry {
            moon_zenith_deg: 95.0,
            ..g
        };
        assert!(passband_moon_to_sky(&HA_7, &below, 21.0, &p).is_err());
        assert!(moon_photons(-1.0, &g, &p).is_err());
        assert!(dark_sky_photons(f64::NAN, 21.0).is_err());
    }

    #[test]
    fn v_band_continuum_matches_the_magnitude() {
        let p = SkyParams::default();
        let g = geo(60.0, 0.0);
        let v = moon_v_magnitude(&g, &p).unwrap();
        let d = moon_photons(551.0, &g, &p).unwrap();
        assert!((d / (V_ZERO_POINT_PHOTONS * 10f64.powf(-0.4 * v)) - 1.0).abs() < 1e-9);
        let sky = dark_sky_photons(551.0, 21.0).unwrap();
        assert!((sky / (V_ZERO_POINT_PHOTONS * 10f64.powf(-0.4 * 21.0)) - 1.0).abs() < 1e-12);
    }
}
