// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Generates tests/data/astronomy_engine_vectors.json: twilight (52N and
// 69.65N), Moon rise/set, topocentric Moon position and target separation,
// and midnight-culmination ("opposition") instants, from astronomy-engine.
//
//   npm install astronomy-engine@2.1.19
//   node scripts/gen_astronomy_engine_vectors.mjs > tests/data/astronomy_engine_vectors.json
//
// cargo test needs no Node: the output is committed.

import * as A from "astronomy-engine";

const sites = {
  nl: { lat: 52.0922, lon: 4.3075, h: 6 },
  tromso: { lat: 69.65, lon: 18.956, h: 10 },
  maunakea: { lat: 19.8207, lon: -155.4681, h: 4200 },
  paranal: { lat: -24.6272, lon: -70.4042, h: 2635 },
};
const obs = (s) => new A.Observer(s.lat, s.lon, s.h);
const iso = (t) => (t ? t.date.toISOString() : null);
const at = (s) => A.MakeTime(new Date(s));

// --- twilight ---------------------------------------------------------
// Night of `date`: dusk searched from the previous noon UTC, dawn after it.
const twilight = [];
for (const [site, dates] of [
  ["nl", ["2026-03-20", "2026-06-21", "2026-09-22", "2026-12-21"]],
  ["tromso", ["2026-03-20", "2026-05-10", "2026-06-21", "2026-08-25", "2026-09-22", "2026-12-21"]],
]) {
  for (const [kind, alt] of [["civil", -6], ["nautical", -12], ["astronomical", -18]]) {
    for (const date of dates) {
      const start = at(`${date}T00:00:00Z`).AddDays(-0.5);
      const dusk = A.SearchAltitude(A.Body.Sun, obs(sites[site]), -1, start, 1, alt);
      const dawn = dusk && A.SearchAltitude(A.Body.Sun, obs(sites[site]), +1, dusk, 1, alt);
      twilight.push({ site, kind, night_of: `${date}T00:00:00Z`, dusk: iso(dusk), dawn: iso(dawn) });
    }
  }
}

// --- Moon rise/set ----------------------------------------------------
const moon_rise_set = [];
for (const [site, from] of [["nl", "2026-12-20"], ["tromso", "2026-12-20"], ["nl", "2026-06-20"]]) {
  const events = { rise: [], set: [] };
  for (const [name, dir] of [["rise", +1], ["set", -1]]) {
    let t = at(`${from}T00:00:00Z`);
    const end = t.AddDays(14);
    while (t.tt < end.tt) {
      // No event within the 2-day window is normal near the polar circle.
      const e = A.SearchRiseSet(A.Body.Moon, obs(sites[site]), dir, t, 2);
      if (e) events[name].push(iso(e));
      t = e ? e.AddDays(0.01) : t.AddDays(2);
    }
  }
  moon_rise_set.push({ site, from: `${from}T00:00:00Z`, ...events });
}

// --- Moon rise/set at high sites (observer height) ----------------------
// SearchRiseSet scales refraction with the air density at the observer's
// elevation and applies no horizon dip for a ground-level observer.
const moon_rise_set_high = [];
for (const site of ["maunakea", "paranal"]) {
  const events = { rise: [], set: [] };
  for (const [name, dir] of [["rise", +1], ["set", -1]]) {
    let t = at("2026-12-20T00:00:00Z");
    const end = t.AddDays(14);
    while (t.tt < end.tt) {
      const e = A.SearchRiseSet(A.Body.Moon, obs(sites[site]), dir, t, 2);
      if (e) events[name].push(iso(e));
      t = e ? e.AddDays(0.01) : t.AddDays(2);
    }
  }
  moon_rise_set_high.push({ site, from: "2026-12-20T00:00:00Z", ...events });
}

// --- topocentric Moon and target separation ---------------------------
const targets = { m31: [10.6847, 41.2688], m42: [83.8221, -5.3911], m45: [56.75, 24.1167] };
const radec = (v) => {
  const r = Math.hypot(v.x, v.y, v.z);
  return [((Math.atan2(v.y, v.x) * 180) / Math.PI + 360) % 360, (Math.asin(v.z / r) * 180) / Math.PI];
};
const moon_topo = [];
for (let i = 0; i < 12; i++) {
  const t = at("2026-12-22T22:00:00Z").AddDays(i * 2.5);
  const o = obs(sites.nl);
  const m = A.Equator(A.Body.Moon, t, o, true, false);
  const rot = A.Rotation_EQJ_EQD(t);
  const sep = {};
  for (const [name, [ra, dec]] of Object.entries(targets)) {
    const v = A.VectorFromSphere(new A.Spherical(dec, ra, 1), t);
    const d = A.RotateVector(rot, v);
    const mv = A.VectorFromSphere(new A.Spherical(m.dec, m.ra * 15, 1), t);
    const dot = (d.x * mv.x + d.y * mv.y + d.z * mv.z) / (Math.hypot(d.x, d.y, d.z) * Math.hypot(mv.x, mv.y, mv.z));
    sep[name] = (Math.acos(Math.min(1, Math.max(-1, dot))) * 180) / Math.PI;
  }
  moon_topo.push({ at: iso(t), site: "nl", ra_of_date_deg: m.ra * 15, dec_of_date_deg: m.dec, sep_deg: sep });
}

// --- Moon elongation / phase (geocentric ecliptic longitude difference) -
const moon_phase = [];
for (let i = 0; i < 16; i++) {
  const t = at("2026-12-01T12:00:00Z").AddDays(i * 2);
  moon_phase.push({
    at: iso(t),
    elongation_deg: A.MoonPhase(t),
    illumination: A.Illumination(A.Body.Moon, t).phase_fraction,
  });
}

// --- opposition (midnight culmination) --------------------------------
// Instant the Sun's RA of date equals the target's RA of date + 180 deg,
// found by bisection on AE vectors, both of date.
const sunRaOfDate = (t) => {
  const v = A.RotateVector(A.Rotation_EQJ_EQD(t), A.GeoVector(A.Body.Sun, t, true));
  return radec(v)[0];
};
const tgtRaOfDate = (t, [ra, dec]) => {
  const v = A.RotateVector(A.Rotation_EQJ_EQD(t), A.VectorFromSphere(new A.Spherical(dec, ra, 1), t));
  return radec(v)[0];
};
const wrap = (x) => ((((x + 180) % 360) + 360) % 360) - 180;
const opposition = [];
const from = at("2026-12-22T00:00:00Z");
for (const [name, tgt] of Object.entries({ ...targets, sirius: [101.2875, -16.7161], antares: [247.3519, -26.432] })) {
  const f = (t) => wrap(sunRaOfDate(t) + 180 - tgtRaOfDate(t, tgt));
  let lo = from;
  const dd = (((-f(from)) % 360) + 360) % 360;
  const guess = from.AddDays(dd / 0.9856);
  let a = guess.AddDays(-30), b = guess.AddDays(30);
  for (let i = 0; i < 60; i++) {
    const m = A.MakeTime(new Date((a.date.getTime() + b.date.getTime()) / 2));
    if (f(m) < 0) a = m; else b = m;
  }
  opposition.push({ name, ra_j2000_deg: tgt[0], dec_j2000_deg: tgt[1], from: iso(from), at: iso(a) });
}

console.log(JSON.stringify({
  meta: { script: "scripts/gen_astronomy_engine_vectors.mjs", astronomy_engine: "2.1.19",
    note: "instants ISO-8601 UTC; angles degrees; AE SearchAltitude/SearchRiseSet for events" },
  sites, twilight, moon_rise_set, moon_rise_set_high, moon_topo, moon_phase, opposition,
}, null, 1));
