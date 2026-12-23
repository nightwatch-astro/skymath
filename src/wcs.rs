// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Linear FITS WCS helpers for the `TAN` (gnomonic) projection: read scale,
//! rotation and parity off a `CD` matrix and convert between pixel and sky.
//!
//! Conventions (FITS WCS Paper I/II):
//!
//! - Pixel coordinates are **1-based**, with the centre of the first pixel at
//!   `(1.0, 1.0)`. `x` is `NAXIS1` (columns), `y` is `NAXIS2` (rows).
//! - `CD` maps pixel offsets from `CRPIX` to intermediate world coordinates in
//!   **degrees**: `ξ = CD1_1·dx + CD1_2·dy` (toward East), `η = CD2_1·dx +
//!   CD2_2·dy` (toward North).
//! - **Rotation** is the position angle (East of North) of the image's `+y`
//!   direction, `atan2(CD1_2, CD2_2)`. An unrotated north-up, east-left frame
//!   (`CD = [[-s, 0], [0, s]]`) reads **0°**. This is the angle by which the
//!   sky must be turned for north to point up in a display with `+y` up.
//! - **Parity** is the sign of `det(CD)`: negative is [`Parity::Normal`] (east
//!   to the left when north is up, as on the sky), positive is
//!   [`Parity::Mirrored`] (a flipped image).
//!
//! No SIP or other distortion terms, no `PV` parameters, no projection other
//! than `TAN`. `CDELT`/`CROTA2` headers convert through
//! [`CdMatrix::from_cdelt_crota2`].

use crate::angle::Angle;
use crate::coords::{gnomonic_project, gnomonic_unproject, Equatorial, GnomonicPoint};
use crate::error::{Error, Result};

/// Handedness of a pixel grid against the sky.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Parity {
    /// `det(CD) < 0`: with north up, east is to the left, as on the sky.
    Normal,
    /// `det(CD) > 0`: the image is mirrored relative to the sky.
    Mirrored,
}

/// A 2×2 FITS `CD` matrix in degrees per pixel.
///
/// ```
/// use skymath::{CdMatrix, Parity};
///
/// // 1.5 arcsec/px, north up, east left.
/// let s = 1.5 / 3600.0;
/// let cd = CdMatrix::new(-s, 0.0, 0.0, s)?;
/// assert!((cd.scale_arcsec_per_pixel() - 1.5).abs() < 1e-9);
/// assert!(cd.rotation().degrees().abs() < 1e-9); // north-up reads 0°
/// assert_eq!(cd.parity(), Parity::Normal);
/// # Ok::<(), skymath::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CdMatrix {
    cd1_1: f64,
    cd1_2: f64,
    cd2_1: f64,
    cd2_2: f64,
}

impl CdMatrix {
    /// Build from `CD1_1, CD1_2, CD2_1, CD2_2` (degrees per pixel).
    ///
    /// # Errors
    /// [`Error::OutOfRange`] when an element is non-finite or the matrix is
    /// singular (zero determinant).
    pub fn new(cd1_1: f64, cd1_2: f64, cd2_1: f64, cd2_2: f64) -> Result<Self> {
        for v in [cd1_1, cd1_2, cd2_1, cd2_2] {
            if !v.is_finite() {
                return Err(Error::OutOfRange {
                    what: "CD matrix element",
                    value: v,
                });
            }
        }
        let det = cd1_1 * cd2_2 - cd1_2 * cd2_1;
        if det == 0.0 {
            return Err(Error::OutOfRange {
                what: "CD matrix determinant",
                value: det,
            });
        }
        Ok(Self {
            cd1_1,
            cd1_2,
            cd2_1,
            cd2_2,
        })
    }

    /// Build from the legacy `CDELT1`, `CDELT2` (degrees per pixel) and
    /// `CROTA2` keywords: `CD = [[cdelt1·cos ρ, −cdelt2·sin ρ], [cdelt1·sin ρ,
    /// cdelt2·cos ρ]]`.
    ///
    /// With `cdelt2 > 0`, [`rotation`](Self::rotation) returns `−CROTA2`.
    ///
    /// # Errors
    /// As [`CdMatrix::new`], and for a non-finite `crota2`.
    pub fn from_cdelt_crota2(cdelt1: f64, cdelt2: f64, crota2: Angle) -> Result<Self> {
        let (s, c) = crota2.radians().sin_cos();
        Self::new(cdelt1 * c, -cdelt2 * s, cdelt1 * s, cdelt2 * c)
    }

    /// The elements `[[CD1_1, CD1_2], [CD2_1, CD2_2]]`.
    #[must_use]
    pub fn elements(self) -> [[f64; 2]; 2] {
        [[self.cd1_1, self.cd1_2], [self.cd2_1, self.cd2_2]]
    }

    /// Determinant, degrees² per pixel².
    #[must_use]
    pub fn determinant(self) -> f64 {
        self.cd1_1 * self.cd2_2 - self.cd1_2 * self.cd2_1
    }

    /// Mean pixel scale, `sqrt(|det|)`, in arcseconds per pixel. Exact for
    /// square pixels; the geometric mean of the two axis scales otherwise.
    #[must_use]
    pub fn scale_arcsec_per_pixel(self) -> f64 {
        self.determinant().abs().sqrt() * 3600.0
    }

    /// Scale along the image `x` axis (columns) in arcseconds per pixel.
    #[must_use]
    pub fn x_scale_arcsec_per_pixel(self) -> f64 {
        self.cd1_1.hypot(self.cd2_1) * 3600.0
    }

    /// Scale along the image `y` axis (rows) in arcseconds per pixel.
    #[must_use]
    pub fn y_scale_arcsec_per_pixel(self) -> f64 {
        self.cd1_2.hypot(self.cd2_2) * 3600.0
    }

    /// Position angle (East of North) of the image `+y` direction, in
    /// `(-180°, 180°]`. North-up reads 0°; see the module notes.
    #[must_use]
    pub fn rotation(self) -> Angle {
        Angle::from_radians(self.cd1_2.atan2(self.cd2_2))
    }

    /// Handedness of the pixel grid.
    #[must_use]
    pub fn parity(self) -> Parity {
        if self.determinant() < 0.0 {
            Parity::Normal
        } else {
            Parity::Mirrored
        }
    }
}

/// A `TAN` world-coordinate system: reference pixel, reference sky position
/// and a [`CdMatrix`].
///
/// ```
/// use skymath::{Angle, CdMatrix, Equatorial, TanWcs};
///
/// let s = 2.0 / 3600.0;
/// let wcs = TanWcs::new(
///     (100.0, 100.0),
///     Equatorial::j2000(Angle::from_degrees(10.0), Angle::from_degrees(20.0))?,
///     CdMatrix::new(-s, 0.0, 0.0, s)?,
/// );
/// // The reference pixel maps to the reference position.
/// let sky = wcs.pixel_to_sky(100.0, 100.0).unwrap();
/// assert!((sky.ra().degrees() - 10.0).abs() < 1e-9);
/// // Moving right (+x) goes toward lower RA: east is left.
/// assert!(wcs.pixel_to_sky(200.0, 100.0).unwrap().ra().degrees() < 10.0);
/// # Ok::<(), skymath::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TanWcs {
    crpix: (f64, f64),
    crval: Equatorial,
    cd: CdMatrix,
}

impl TanWcs {
    /// Build from `CRPIX` (1-based pixel), `CRVAL` and the `CD` matrix. The
    /// result of every conversion carries `crval`'s epoch.
    #[must_use]
    pub fn new(crpix: (f64, f64), crval: Equatorial, cd: CdMatrix) -> Self {
        Self { crpix, crval, cd }
    }

    /// The `CD` matrix.
    #[must_use]
    pub fn cd(self) -> CdMatrix {
        self.cd
    }

    /// The reference sky position.
    #[must_use]
    pub fn crval(self) -> Equatorial {
        self.crval
    }

    /// The reference pixel, 1-based.
    #[must_use]
    pub fn crpix(self) -> (f64, f64) {
        self.crpix
    }

    /// Sky position of a (1-based, fractional) pixel. `None` for non-finite
    /// input or a pixel at or beyond the tangent plane's horizon.
    #[must_use]
    pub fn pixel_to_sky(self, x: f64, y: f64) -> Option<Equatorial> {
        let dx = x - self.crpix.0;
        let dy = y - self.crpix.1;
        let xi = (self.cd.cd1_1 * dx + self.cd.cd1_2 * dy).to_radians();
        let eta = (self.cd.cd2_1 * dx + self.cd.cd2_2 * dy).to_radians();
        // TAN: the intermediate coordinates in radians are the tangent-plane
        // coordinates themselves.
        gnomonic_unproject(
            self.crval,
            GnomonicPoint {
                east: xi,
                north: eta,
            },
        )
    }

    /// Pixel position (1-based, fractional) of a sky position. `None` when
    /// the position is on or beyond the tangent horizon. Epochs are not
    /// reconciled: pass a position in `crval`'s epoch.
    #[must_use]
    pub fn sky_to_pixel(self, sky: Equatorial) -> Option<(f64, f64)> {
        let p = gnomonic_project(self.crval, sky)?;
        let (xi, eta) = (p.east.to_degrees(), p.north.to_degrees());
        let det = self.cd.determinant();
        let dx = (self.cd.cd2_2 * xi - self.cd.cd1_2 * eta) / det;
        let dy = (-self.cd.cd2_1 * xi + self.cd.cd1_1 * eta) / det;
        Some((self.crpix.0 + dx, self.crpix.1 + dy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: f64 = 1.5 / 3600.0;

    fn eq(ra: f64, dec: f64) -> Equatorial {
        Equatorial::j2000(Angle::from_degrees(ra), Angle::from_degrees(dec)).unwrap()
    }

    #[test]
    fn north_up_east_left_reads_zero_degrees() {
        let cd = CdMatrix::new(-S, 0.0, 0.0, S).unwrap();
        assert!(cd.rotation().degrees().abs() < 1e-12);
        assert_eq!(cd.parity(), Parity::Normal);
        assert!((cd.scale_arcsec_per_pixel() - 1.5).abs() < 1e-9);
    }

    #[test]
    fn golden_rotations() {
        // Rotating the frame by r (image-up at PA r) with normal parity:
        // CD = [[-s cos r, s sin r], [s sin r, s cos r]]... derived from
        // up = (xi, eta) = (CD1_2, CD2_2) = s (sin r, cos r).
        for (r, want) in [
            (0.0, 0.0),
            (90.0, 90.0),
            (180.0, 180.0),
            (-90.0, -90.0),
            (30.0, 30.0),
        ] {
            let (sn, cs) = f64::to_radians(r).sin_cos();
            let cd = CdMatrix::new(-S * cs, S * sn, S * sn, S * cs).unwrap();
            assert_eq!(cd.parity(), Parity::Normal, "r={r}");
            let got = cd.rotation().degrees();
            let diff = ((got - want + 540.0) % 360.0) - 180.0;
            assert!(diff.abs() < 1e-9, "r={r} got={got}");
        }
    }

    #[test]
    fn mirrored_parity_is_detected() {
        let cd = CdMatrix::new(S, 0.0, 0.0, S).unwrap();
        assert_eq!(cd.parity(), Parity::Mirrored);
        assert!(cd.rotation().degrees().abs() < 1e-12);
    }

    #[test]
    fn upside_down_normal_frame_reads_180() {
        let cd = CdMatrix::new(S, 0.0, 0.0, -S).unwrap();
        assert_eq!(cd.parity(), Parity::Normal);
        assert!((cd.rotation().degrees().abs() - 180.0).abs() < 1e-9);
    }

    #[test]
    fn rectangular_pixels_have_separate_axis_scales() {
        let cd = CdMatrix::new(-2.0 / 3600.0, 0.0, 0.0, 1.0 / 3600.0).unwrap();
        assert!((cd.x_scale_arcsec_per_pixel() - 2.0).abs() < 1e-9);
        assert!((cd.y_scale_arcsec_per_pixel() - 1.0).abs() < 1e-9);
        assert!((cd.scale_arcsec_per_pixel() - 2.0_f64.sqrt()).abs() < 1e-9);
    }

    #[test]
    fn crota2_maps_to_negative_rotation() {
        let cd = CdMatrix::from_cdelt_crota2(-S, S, Angle::from_degrees(25.0)).unwrap();
        assert!((cd.rotation().degrees() + 25.0).abs() < 1e-9);
        assert!((cd.scale_arcsec_per_pixel() - 1.5).abs() < 1e-9);
    }

    #[test]
    fn rejects_singular_and_non_finite() {
        assert!(CdMatrix::new(0.0, 0.0, 0.0, 0.0).is_err());
        assert!(CdMatrix::new(1.0, 2.0, 2.0, 4.0).is_err());
        assert!(CdMatrix::new(f64::NAN, 0.0, 0.0, 1.0).is_err());
    }

    #[test]
    fn tan_axes_point_the_right_way() {
        let wcs = TanWcs::new(
            (50.0, 50.0),
            eq(10.0, 20.0),
            CdMatrix::new(-S, 0.0, 0.0, S).unwrap(),
        );
        let up = wcs.pixel_to_sky(50.0, 150.0).unwrap();
        assert!(up.dec().degrees() > 20.0);
        assert!((up.ra().degrees() - 10.0).abs() < 1e-6);
        let right = wcs.pixel_to_sky(150.0, 50.0).unwrap();
        assert!(right.ra().degrees() < 10.0); // east is left
                                              // 100 px * 1.5" = 150" north of the centre.
        assert!((up.dec().degrees() - 20.0 - 150.0 / 3600.0).abs() < 1e-7);
    }

    #[test]
    fn pixel_sky_round_trip_with_rotation_and_mirror() {
        for cd in [
            CdMatrix::from_cdelt_crota2(-S, S, Angle::from_degrees(37.0)).unwrap(),
            CdMatrix::from_cdelt_crota2(S, S, Angle::from_degrees(-110.0)).unwrap(),
        ] {
            let wcs = TanWcs::new((1000.5, 750.5), eq(350.0, 60.0), cd);
            for (x, y) in [
                (1.0, 1.0),
                (2000.0, 1500.0),
                (1000.5, 750.5),
                (37.25, 1400.75),
            ] {
                let sky = wcs.pixel_to_sky(x, y).unwrap();
                let (bx, by) = wcs.sky_to_pixel(sky).unwrap();
                assert!(
                    (bx - x).abs() < 1e-6 && (by - y).abs() < 1e-6,
                    "{x},{y} -> {bx},{by}"
                );
            }
        }
    }

    #[test]
    fn crval_maps_to_crpix_and_wraps_ra() {
        let wcs = TanWcs::new(
            (10.0, 20.0),
            eq(0.001, 5.0),
            CdMatrix::new(-S, 0.0, 0.0, S).unwrap(),
        );
        let (x, y) = wcs.sky_to_pixel(eq(0.001, 5.0)).unwrap();
        assert!((x - 10.0).abs() < 1e-9 && (y - 20.0).abs() < 1e-9);
        let left = wcs.pixel_to_sky(10.0 + 3600.0, 20.0).unwrap();
        assert!(left.ra().degrees() > 358.0); // wrapped below 0
    }

    #[test]
    fn far_side_of_the_sky_has_no_pixel() {
        let wcs = TanWcs::new(
            (1.0, 1.0),
            eq(0.0, 0.0),
            CdMatrix::new(-S, 0.0, 0.0, S).unwrap(),
        );
        assert!(wcs.sky_to_pixel(eq(180.0, 0.0)).is_none());
    }
}
