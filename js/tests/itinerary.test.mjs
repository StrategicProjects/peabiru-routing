// detailedItineraries(): the rows as GeoJSON features or plain rows, the
// same through the pool of workers as on the calling thread, and the
// checks.

import assert from "node:assert/strict";
import { test, after } from "node:test";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, sampleNetwork, samplePoints } from "./helpers.mjs";

const net = await sampleNetwork();
const pool = await peabiru.buildNetwork({
  pbf: read("spo_osm.pbf"),
  gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }],
  nThreads: 3,
});
after(() => pool.free());

const pts = samplePoints();
const take = (idx) => ({ id: idx.map((i) => pts.id[i]), lon: idx.map((i) => pts.lon[i]), lat: idx.map((i) => pts.lat[i]) });
const o = take([0, 1, 2, 3, 4, 5, 6]);
const d = take([7, 8, 9, 10, 11, 12, 13]);
const COLS = [
  "from_id", "from_lat", "from_lon", "to_id", "to_lat", "to_lon", "option", "departure_time",
  "total_duration", "total_distance", "segment", "mode", "segment_duration", "wait", "distance", "route",
];

test("features with their properties, the same with workers", async () => {
  const fc = await peabiru.detailedItineraries(net, o, d, { mode: "WALK", departureDatetime: DEPARTURE });
  assert.equal(fc.type, "FeatureCollection");
  assert.ok(fc.features.length > 0);
  for (const f of fc.features) {
    assert.deepEqual(Object.keys(f.properties), COLS);
    assert.equal(f.geometry.type, "LineString");
    assert.ok(f.geometry.coordinates.length >= 2);
    assert.equal(f.properties.departure_time, "14:00:00");
  }
  const again = await peabiru.detailedItineraries(pool, o, d, { mode: "WALK", departureDatetime: DEPARTURE });
  assert.deepEqual(again, fc);
  const rows = await peabiru.detailedItineraries(pool, o, d, { mode: "WALK", departureDatetime: DEPARTURE, dropGeometry: true });
  assert.deepEqual(rows, fc.features.map((f) => f.properties));
});

test("pairs, allToAll and the checks", async () => {
  const a = await peabiru.detailedItineraries(net, take([0, 1]), take([2, 3, 4]), {
    mode: "CAR", departureDatetime: DEPARTURE, allToAll: true, dropGeometry: true,
  });
  const pairs = [...new Set(a.map((r) => `${r.from_id}>${r.to_id}`))];
  assert.equal(pairs.length, 6);
  const warnings = [];
  await peabiru.detailedItineraries(net, take([0]), take([2, 3]), {
    mode: "CAR", departureDatetime: DEPARTURE, dropGeometry: true, onWarning: (w) => warnings.push(w),
  });
  assert.ok(warnings.some((w) => w.includes("'origins' was expanded")));
  await assert.rejects(peabiru.detailedItineraries(net, take([0, 1]), take([2, 3, 4]), { mode: "CAR", departureDatetime: DEPARTURE }), /same number of rows/);
  const ids = await peabiru.detailedItineraries(net, o, d, { mode: "CAR", departureDatetime: DEPARTURE, osmLinkIds: true });
  for (const f of ids.features) {
    assert.match(f.properties.osm_id_list, /^\[(\d+(, \d+)*)?\]$/);
    assert.match(f.properties.edge_id_list, /^\[(\d+(, \d+)*)?\]$/);
    assert.equal(f.properties.board_stop_id, "");
  }
  await assert.rejects(peabiru.detailedItineraries(net, o, d, { departureDatetime: DEPARTURE, osmLinkIds: true, dropGeometry: true }), /dropGeometry/);
  await assert.rejects(peabiru.detailedItineraries(net, o, d, { departureDatetime: DEPARTURE, suboptimalMinutes: 3 }), /Must be 0/);
});

test("public transport on the sample's frequency-based feed: expected waits, said once", async () => {
  const from = take([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
  const to = take([12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23]);
  const opts = { mode: ["WALK", "TRANSIT"], departureDatetime: DEPARTURE, dropGeometry: true };
  const warnings = [];
  const rows = await peabiru.detailedItineraries(net, from, to, { ...opts, onWarning: (w) => warnings.push(w) });
  assert.equal(warnings.length, 1);
  assert.match(warnings[0], /frequency-based trips/);
  const keys = Object.keys(rows[0]);
  assert.deepEqual(keys.slice(keys.indexOf("wait"), keys.indexOf("wait") + 4), ["wait", "expected_wait", "distance", "route"]);
  const rides = rows.filter((r) => r.route !== "");
  assert.ok(rides.length > 5);
  for (const r of rows) {
    // every route of the sample runs by frequency without exact_times
    assert.equal(r.expected_wait, r.route !== "");
    // a minute to board and half a headway (a minute, at least)
    if (r.route !== "") assert.ok(r.wait >= 1.5);
    else assert.equal(r.wait, 0);
    assert.equal(r.option, 1);
  }
  // the same on every call, and through the workers, where it is said once too
  const quiet = { ...opts, onWarning: () => {} };
  assert.deepEqual(await peabiru.detailedItineraries(net, from, to, quiet), rows);
  const pooled = [];
  assert.deepEqual(await peabiru.detailedItineraries(pool, from, to, { ...opts, onWarning: (w) => pooled.push(w) }), rows);
  assert.deepEqual(pooled, warnings);
  // the fastest option of tripOptions() on total time
  const best = await peabiru.tripOptions(net, from, to, { ...quiet, criteria: ["TIME"], rideDetails: true });
  const legs = best.itineraries.filter((r) => r.option === 1);
  const detailed = await peabiru.detailedItineraries(net, from, to, { ...quiet, rideDetails: true });
  assert.equal(legs.length, detailed.length);
  detailed.forEach((r, k) => {
    for (const c of ["from_id", "to_id", "segment", "mode", "segment_duration", "wait", "distance", "route", "trip_id", "pattern", "board_stop_id", "alight_stop_id"]) {
      assert.equal(r[c], legs[k][c], c);
    }
    if (r.expected_wait) assert.ok(r.trip_id);
  });
  // features carry the property
  const fc = await peabiru.detailedItineraries(net, take([0]), take([20]), { mode: ["WALK", "TRANSIT"], departureDatetime: DEPARTURE, onWarning: () => {} });
  assert.ok(fc.features.every((f) => typeof f.properties.expected_wait === "boolean"));
  // alternatives: the fastest of them is the itinerary above; slower ones are not kept
  const alt = await peabiru.detailedItineraries(net, from, to, { ...quiet, shortestPath: false });
  const fastest = (list) => {
    const m = new Map();
    for (const r of list) m.set(`${r.from_id} ${r.to_id}`, Math.min(m.get(`${r.from_id} ${r.to_id}`) ?? Infinity, r.total_duration));
    return [...m.entries()].sort();
  };
  assert.deepEqual(fastest(alt), fastest(rows));
  await assert.rejects(
    peabiru.detailedItineraries(net, from, to, { ...quiet, shortestPath: false, suboptimalMinutes: 5 }),
    /Must be 0 on a network with frequency-based trips/,
  );
  // 200 departure minutes are no problem to a search that draws nothing
  await peabiru.detailedItineraries(net, take([0]), take([20]), { ...quiet, shortestPath: false, timeWindow: 200, maxTripDuration: 30 });
  // fares
  const fares = await peabiru.setupFareStructure(net, 4.4, { by: "MODE" });
  const fared = await peabiru.detailedItineraries(net, from, to, { ...quiet, fareStructure: fares });
  assert.deepEqual(fared.map((r) => r.total_duration), rows.map((r) => r.total_duration));
  assert.ok(fared.every((r) => typeof r.total_fare === "number" && typeof r.expected_wait === "boolean"));
  // street itineraries on the same network: no property, no warning
  const street = [];
  const walk = await peabiru.detailedItineraries(net, from, to, { mode: "WALK", departureDatetime: DEPARTURE, dropGeometry: true, onWarning: (w) => street.push(w) });
  assert.ok(walk.every((r) => !("expected_wait" in r)));
  assert.deepEqual(street, []);
});

test("scenarios slow the car, the same with workers", async () => {
  const opts = { mode: "CAR", departureDatetime: DEPARTURE, dropGeometry: true };
  const base = await peabiru.detailedItineraries(net, o, d, opts);
  assert.deepEqual(await peabiru.detailedItineraries(net, o, d, { ...opts, carspeedScale: 1 }), base);
  const slow = await peabiru.detailedItineraries(net, o, d, { ...opts, carspeedScale: 0.5 });
  assert.equal(slow.length, base.length);
  assert.ok(slow.every((r, i) => r.total_duration >= base[i].total_duration));
  assert.ok(slow.some((r, i) => r.total_duration > base[i].total_duration));
  assert.deepEqual(await peabiru.detailedItineraries(pool, o, d, { ...opts, carspeedScale: 0.5 }), slow);
});

test("rideDetails adds its properties after route, null on street legs", async () => {
  const ride = ["trip_id", "pattern", "direction_id", "board_stop_id", "alight_stop_id", "board_stop_sequence", "alight_stop_sequence"];
  const base = { mode: "WALK", departureDatetime: DEPARTURE, dropGeometry: true };
  const plain = await peabiru.detailedItineraries(net, o, d, base);
  const rows = await peabiru.detailedItineraries(net, o, d, { ...base, rideDetails: true });
  assert.ok(rows.length > 0);
  for (const [k, r] of rows.entries()) {
    assert.deepEqual(Object.keys(r), [...COLS, ...ride]);
    for (const c of ride) assert.equal(r[c], null);
    assert.deepEqual(Object.fromEntries(COLS.map((c) => [c, r[c]])), plain[k]);
  }
  assert.deepEqual(await peabiru.detailedItineraries(pool, o, d, { ...base, rideDetails: true }), rows);
  const both = await peabiru.detailedItineraries(net, o, d, { mode: "WALK", departureDatetime: DEPARTURE, rideDetails: true, osmLinkIds: true });
  assert.deepEqual(Object.keys(both.features[0].properties), [...COLS, ...ride, "osm_id_list", "edge_id_list"]);
  await assert.rejects(peabiru.detailedItineraries(net, o, d, { ...base, rideDetails: "yes" }), /rideDetails/);
});
