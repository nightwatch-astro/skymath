// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Rectilinear optics: plate scale and field of view from a sensor and a focal
//! length.
//!
//! The field is exact for a rectilinear (gnomonic) lens or telescope:
//! `fov = 2·atan(extent / 2f)`, which is what a tangent-plane projection
//! draws. It differs from the small-angle form `extent / f` by 0.1% at a
//! 6.7° field and about 1% at 20°. Binning is the caller's: multiply the
//! pixel size by the binning factor first.
//!
//! The arcseconds-per-radian constant is [`ARCSEC_PER_RADIAN`](crate::ARCSEC_PER_RADIAN)
//! (206 264.806…), so the familiar `206.265 · pixel_µm / focal_mm` rule of
//! thumb is `ARCSEC_PER_RADIAN / 1000 · pixel_µm / focal_mm` here.

use crate::angle::{Angle, ARCSEC_PER_RADIAN};
use crate::error::{Error, Result};

fn positive(what: &'static str, value: f64) -> Result<f64> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(Error::OutOfRange { what, value })
    }
}

/// Plate scale in arcseconds per pixel: `ARCSEC_PER_RADIAN · pixel / focal`.
///
/// # Errors
/// [`Error::OutOfRange`] when either input is not finite and positive.
///
/// ```
/// use skymath::plate_scale_arcsec_per_pixel;
///
/// // 3.76 µm pixels at 400 mm: the 206.265 rule gives 1.939 "/px.
/// let s = plate_scale_arcsec_per_pixel(3.76, 400.0)?;
/// assert!((s - 1.9388).abs() < 1e-3);
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn plate_scale_arcsec_per_pixel(pixel_um: f64, focal_mm: f64) -> Result<f64> {
    let p = positive("pixel size", pixel_um)?;
    let f = positive("focal length", focal_mm)?;
    Ok(ARCSEC_PER_RADIAN / 1000.0 * p / f)
}

/// Field of view subtended by a linear extent (mm) at a focal length (mm):
/// `2·atan(extent / 2f)`.
///
/// # Errors
/// [`Error::OutOfRange`] when either input is not finite and positive.
///
/// ```
/// use skymath::field_of_view;
///
/// // A 36 mm frame at 50 mm: 39.6°.
/// let fov = field_of_view(36.0, 50.0)?;
/// assert!((fov.degrees() - 39.5978).abs() < 1e-3);
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn field_of_view(extent_mm: f64, focal_mm: f64) -> Result<Angle> {
    let e = positive("sensor extent", extent_mm)?;
    let f = positive("focal length", focal_mm)?;
    Ok(Angle::from_radians(2.0 * (e / (2.0 * f)).atan()))
}

/// Width and height field of view of a sensor of `width_px × height_px`
/// pixels of `pixel_um` microns at `focal_mm`.
///
/// # Errors
/// [`Error::OutOfRange`] for a zero pixel count or a non-positive size.
///
/// ```
/// use skymath::sensor_field_of_view;
///
/// // 6248 × 4176 px of 3.76 µm at 400 mm.
/// let (w, h) = sensor_field_of_view(6248, 4176, 3.76, 400.0)?;
/// assert!((w.degrees() - 3.3646).abs() < 1e-3);
/// assert!(h < w);
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn sensor_field_of_view(
    width_px: u32,
    height_px: u32,
    pixel_um: f64,
    focal_mm: f64,
) -> Result<(Angle, Angle)> {
    let (w, h) = sensor_extent_mm(width_px, height_px, pixel_um)?;
    Ok((field_of_view(w, focal_mm)?, field_of_view(h, focal_mm)?))
}

/// Diagonal field of view of a sensor: `2·atan(diagonal / 2f)`. This is the
/// diagonal of the sensor, not the hypotenuse of the two axis fields.
///
/// # Errors
/// As [`sensor_field_of_view`].
///
/// ```
/// use skymath::{sensor_diagonal_field_of_view, sensor_field_of_view};
///
/// let d = sensor_diagonal_field_of_view(6248, 4176, 3.76, 400.0)?;
/// let (w, _) = sensor_field_of_view(6248, 4176, 3.76, 400.0)?;
/// assert!(d > w);
/// # Ok::<(), skymath::Error>(())
/// ```
pub fn sensor_diagonal_field_of_view(
    width_px: u32,
    height_px: u32,
    pixel_um: f64,
    focal_mm: f64,
) -> Result<Angle> {
    let (w, h) = sensor_extent_mm(width_px, height_px, pixel_um)?;
    field_of_view(w.hypot(h), focal_mm)
}

fn sensor_extent_mm(width_px: u32, height_px: u32, pixel_um: f64) -> Result<(f64, f64)> {
    let p = positive("pixel size", pixel_um)?;
    let w = positive("sensor width", f64::from(width_px))?;
    let h = positive("sensor height", f64::from(height_px))?;
    Ok((w * p / 1000.0, h * p / 1000.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plate_scale_matches_the_206265_rule() {
        let s = plate_scale_arcsec_per_pixel(3.76, 400.0).unwrap();
        assert!((s - 206.264_806 * 3.76 / 400.0).abs() < 1e-6);
    }

    #[test]
    fn fov_is_exact_gnomonic_not_small_angle() {
        // 100 mm extent at 50 mm focal: tan(half) = 1 -> 90°.
        assert!((field_of_view(100.0, 50.0).unwrap().degrees() - 90.0).abs() < 1e-9);
        // Small field: close to extent / f.
        let small = field_of_view(1.0, 1000.0).unwrap().radians();
        assert!((small - 0.001).abs() < 1e-9);
    }

    #[test]
    fn sensor_field_golden_and_consistent_with_scale() {
        let (w, h) = sensor_field_of_view(6248, 4176, 3.76, 400.0).unwrap();
        // 6248 * 3.76 µm = 23.492 mm; 2 atan(23.492/800) = 3.3646°.
        assert!((w.degrees() - 3.3646).abs() < 1e-3, "{}", w.degrees());
        assert!((h.degrees() - 2.2494).abs() < 1e-3, "{}", h.degrees());
        let small = plate_scale_arcsec_per_pixel(3.76, 400.0).unwrap() * 6248.0 / 3600.0;
        assert!((w.degrees() - small).abs() < 0.001 * small);
    }

    #[test]
    fn diagonal_is_wider_than_either_axis_and_below_their_hypotenuse() {
        let (w, h) = sensor_field_of_view(6248, 4176, 3.76, 400.0).unwrap();
        let d = sensor_diagonal_field_of_view(6248, 4176, 3.76, 400.0).unwrap();
        assert!(d > w && d > h);
        assert!(d.degrees() <= w.degrees().hypot(h.degrees()) + 1e-12);
    }

    #[test]
    fn rejects_bad_inputs() {
        assert!(plate_scale_arcsec_per_pixel(0.0, 400.0).is_err());
        assert!(plate_scale_arcsec_per_pixel(3.76, -1.0).is_err());
        assert!(field_of_view(f64::NAN, 400.0).is_err());
        assert!(sensor_field_of_view(0, 100, 3.76, 400.0).is_err());
        assert!(sensor_diagonal_field_of_view(100, 100, f64::INFINITY, 400.0).is_err());
    }
}
