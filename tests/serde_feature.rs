// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exercises the optional `serde` feature (FR-X3): the wire form of
//! `Constellation` is a documented contract. Derive round trips of the other
//! public types are not tested; they only exercise serde itself.
//! Only compiled/run with `--features serde`.
#![cfg(feature = "serde")]

use skymath::Constellation;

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
