#![doc = include_str!("../README.md")]
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
#![warn(missing_docs)]

pub mod angle;
pub mod constellation;
mod constellation_data;
pub mod coords;
pub mod error;
pub mod fov;
pub mod frames;
#[doc = include_str!("../docs/guide.md")]
pub mod guide {}
pub mod moon;
pub mod night;
pub mod observer;
pub mod sky_brightness;
pub mod sun;
pub mod time;
pub mod wcs;

// `#[doc(inline)]` puts each item's canonical rustdoc page at the crate root
// (`skymath/struct.Angle.html`, `skymath/fn.alt_az.html`), matching the
// re-exported-from-the-root API and the docs.rs links in the README and guide;
// without it the canonical page lives at the submodule path instead.
#[doc(inline)]
pub use angle::{
    axial_distance, axial_mean, circular_distance, circular_mean, format_dec, format_ra, parse_dec,
    parse_ra, Angle, AxialMean, CircularMean, ParseMode, Separator, SexaStyle, ARCSEC_PER_RADIAN,
};
#[doc(inline)]
pub use constellation::{constellation, Constellation};
#[doc(inline)]
pub use coords::{
    apply_offset, gnomonic_project, gnomonic_unproject, position_angle, precess, separation,
    tangent_offset, transport_position_angle, Epoch, Equatorial, GnomonicPoint, TangentOffset,
};
#[doc(inline)]
pub use error::{Error, Result};
#[doc(inline)]
pub use fov::{
    field_of_view, plate_scale_arcsec_per_pixel, sensor_diagonal_field_of_view,
    sensor_field_of_view,
};
#[doc(inline)]
pub use frames::{from_ecliptic, from_galactic, to_ecliptic, to_galactic, Ecliptic, Galactic};
#[doc(inline)]
pub use moon::{
    lunar_separation, moon_age_from_full_days, moon_avoidance_lorentzian,
    moon_avoidance_lorentzian_at_age, moon_crossings, moon_distance_km, moon_elongation,
    moon_illumination, moon_phase, moon_phase_angle, moon_position, moon_position_topocentric,
    moon_rise_set, MoonPhase,
};
#[doc(inline)]
pub use night::{observing_night, observing_night_at_longitude, observing_night_bounds};
#[cfg(feature = "tz")]
pub use night::{observing_night_bounds_in_zone, observing_night_in_zone};
#[doc(inline)]
pub use observer::{
    airmass, alt_az, altitude_crossings, field_rotation_rate, hour_angle, parallactic_angle,
    refraction_apparent_to_true, refraction_true_to_apparent, transit, CrossingOutcome, Horizontal,
    Location,
};
#[doc(inline)]
pub use sky_brightness::{
    dark_sky_photons, moon_photons, moon_v_magnitude, passband_moon_to_sky, MoonGeometry, SkyParams,
};
#[doc(inline)]
pub use sun::{next_opposition, sun_position, twilight, Twilight, TwilightOutcome};
#[doc(inline)]
pub use time::{
    datetime_to_mjd, format_date_obs, gmst, jd_to_mjd, julian_date, julian_epoch_of, lst,
    mjd_to_datetime, mjd_to_jd, parse_date_obs,
};
#[doc(inline)]
pub use wcs::{CdMatrix, Parity, TanWcs};
