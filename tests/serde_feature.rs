// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exercises the optional `serde` feature (FR-X3): the wire form of
//! `Constellation` is a documented contract. Derive round trips of the other
//! public types are not tested; they only exercise serde itself.
//! Only compiled/run with `--features serde`.
#![cfg(feature = "serde")]

use skymath::{
    Angle, Constellation, CrossingOutcome, Ecliptic, Epoch, Equatorial, Galactic, GnomonicPoint,
    Horizontal, Location, ParseMode, Separator, SexaStyle, TangentOffset, Twilight,
    TwilightOutcome,
};

/// Compile-time guard for the README promise that every public data type
/// implements `Serialize` and `Deserialize`. Dropping a derive fails the
/// build; the derive output itself is serde's to test, so nothing runs.
#[allow(dead_code)]
fn public_types_implement_serde<T: serde::Serialize + serde::de::DeserializeOwned>() {}

#[allow(dead_code)]
fn assert_public_types_implement_serde() {
    public_types_implement_serde::<Angle>();
    public_types_implement_serde::<Constellation>();
    public_types_implement_serde::<CrossingOutcome>();
    public_types_implement_serde::<Ecliptic>();
    public_types_implement_serde::<Epoch>();
    public_types_implement_serde::<Equatorial>();
    public_types_implement_serde::<Galactic>();
    public_types_implement_serde::<GnomonicPoint>();
    public_types_implement_serde::<Horizontal>();
    public_types_implement_serde::<Location>();
    public_types_implement_serde::<ParseMode>();
    public_types_implement_serde::<Separator>();
    public_types_implement_serde::<SexaStyle>();
    public_types_implement_serde::<TangentOffset>();
    public_types_implement_serde::<Twilight>();
    public_types_implement_serde::<TwilightOutcome>();
}

fn round_trip<T>(value: &T) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned,
{
    serde_json::from_str(&serde_json::to_string(value).unwrap()).unwrap()
}

#[test]
fn constellation_wire_form_is_the_iau_abbreviation() {
    for c in Constellation::ALL {
        assert_eq!(c, round_trip(&c));
        assert_eq!(
            serde_json::to_string(&c).unwrap(),
            format!("\"{}\"", c.abbreviation())
        );
    }
}
