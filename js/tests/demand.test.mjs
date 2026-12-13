// assignDemand(): the JavaScript layer (the demand, the options, rows and
// missing values), inline and on workers, and the sums that hold between
// the tables. The values are checked in the core and made again from the
// itineraries and the expanded matrix by the Python tests.

import assert from "node:assert/strict";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, sampleNetwork, samplePoints } from "./helpers.mjs";

/** A table of demand between the sample points, as rows. */
function someDemand(points, keep = 5) {
  const rows = [];
  points.id.forEach((from, i) => points.id.forEach((to, j) => {
    if (i !== j && (i * 7 + j * 3) % keep === 0) rows.push({ from_id: from, to_id: to, trips: ((i + 2 * j) % 9) + 0.5 + (i % 8) / 8 });
  }));
  return rows;
}

const OPTIONS = { departureDatetime: DEPARTURE, timeWindow: 20 };
const sum = (rows, k) => rows.reduce((a, r) => a + (r[k] ?? 0), 0);
const close = (a, b) => Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a), Math.abs(b));

test("assignDemand: four tables that add up", async () => {
  const net = await sampleNetwork();
  const points = samplePoints();
  const demand = someDemand(points);
  const x = await peabiru.assignDemand(net, demand, points, points, OPTIONS);
  assert.deepEqual(Object.keys(x), ["segments", "stops", "routes", "pairs"]);
  assert.deepEqual(Object.keys(x.segments[0]), ["pattern", "route_id", "direction_id", "stop_sequence", "from_stop_id", "to_stop_id", "load"]);
  assert.deepEqual(Object.keys(x.stops[0]), ["stop_id", "boardings", "alightings", "transfers_in", "first_boardings"]);
  assert.deepEqual(Object.keys(x.routes[0]), [
    "route_id", "direction_id", "boardings", "passenger_km", "passenger_hours", "max_load", "max_load_from_stop_id", "max_load_to_stop_id",
  ]);
  assert.deepEqual(Object.keys(x.pairs[0]), [
    "from_id", "to_id", "trips", "assigned", "direct", "unassigned", "travel_time", "rides", "wait_time", "walk_time", "ride_time",
  ]);
  // one row per row of the demand, in its order
  assert.deepEqual(x.pairs.map((p) => [p.from_id, p.to_id, p.trips]), demand.map((r) => [r.from_id, r.to_id, r.trips]));
  assert.ok(sum(x.pairs, "assigned") > 0 && x.segments.length > 10);
  for (const p of x.pairs) {
    assert.ok(close(p.assigned + p.direct + p.unassigned, p.trips));
    const means = [p.travel_time, p.rides, p.wait_time, p.walk_time, p.ride_time];
    if (p.assigned === 0) assert.ok(means.every((v) => v === null));
    else {
      assert.ok(means.every((v) => typeof v === "number"));
      assert.ok(close(p.wait_time + p.walk_time + p.ride_time, p.travel_time));
    }
  }
  assert.ok(close(sum(x.stops, "first_boardings"), sum(x.pairs, "assigned")));
  assert.ok(close(sum(x.stops, "boardings"), sum(x.stops, "alightings")));
  assert.ok(close(sum(x.stops, "boardings"), sum(x.routes, "boardings")));
  assert.ok(x.stops.every((s) => close(s.first_boardings + s.transfers_in, s.boardings)));
  assert.ok(x.segments.every((s) => s.load > 0 && Number.isInteger(s.pattern) && s.stop_sequence >= 1));
  assert.ok(x.routes.every((r) => r.direction_id === null || r.direction_id === 0 || r.direction_id === 1));
  assert.ok(x.routes.every((r) => r.passenger_km === null || r.passenger_km > 0));
  // the segments are those of transitPatterns(), between the stops they name
  const { pattern_stops: ps } = await peabiru.transitPatterns(net);
  const at = new Map(ps.map((r) => [`${r.pattern} ${r.stop_sequence}`, r.stop_id]));
  for (const s of x.segments) {
    assert.equal(at.get(`${s.pattern} ${s.stop_sequence}`), s.from_stop_id);
    assert.equal(at.get(`${s.pattern} ${s.stop_sequence + 1}`), s.to_stop_id);
  }

  // the demand as columns, the defaults spelled out, and nThreads: the same
  const columns = {
    from_id: demand.map((r) => r.from_id), to_id: demand.map((r) => r.to_id), trips: Float64Array.from(demand, (r) => r.trips),
  };
  const same = await peabiru.assignDemand(net, columns, points, points, {
    ...OPTIONS, method: "shortest", mode: ["walk", "TRANSIT"], modeEgress: "WALK", maxRides: 3, nThreads: 2,
  });
  assert.deepEqual(same, x);
  // twice the demand is twice the passengers, exactly
  const twice = await peabiru.assignDemand(net, demand.map((r) => ({ ...r, trips: r.trips * 2 })), points, points, OPTIONS);
  assert.deepEqual(twice.segments.map((s) => s.load), x.segments.map((s) => s.load * 2));
  assert.deepEqual(twice.pairs.map((p) => p.travel_time), x.pairs.map((p) => p.travel_time));
});

test("assignDemand: the demand shared by frequency", async () => {
  const net = await sampleNetwork();
  const points = samplePoints();
  const demand = someDemand(points, 4);
  const byTimetable = await peabiru.assignDemand(net, demand, points, points, OPTIONS);
  const fs = { ...OPTIONS, method: "frequency_share" };
  const x = await peabiru.assignDemand(net, demand, points, points, fs);
  for (const t of ["segments", "stops", "routes", "pairs"]) {
    assert.deepEqual(Object.keys(x[t][0]), Object.keys(byTimetable[t][0]));
  }
  assert.ok(x.segments.length > 10);
  assert.notDeepEqual(x.segments, byTimetable.segments);
  // every pair is whole in one of the three
  for (const p of x.pairs) {
    assert.equal([p.assigned, p.direct, p.unassigned].filter((v) => v === p.trips).length, 1);
    assert.equal(p.travel_time === null, p.assigned === 0);
    if (p.assigned > 0) {
      assert.ok(close(p.wait_time + p.walk_time + p.ride_time, p.travel_time));
      assert.ok(p.rides >= 1 && p.rides <= 3 + 1e-9 && p.wait_time > 1);
    }
  }
  const assigned = sum(x.pairs, "assigned");
  assert.ok(close(sum(x.stops, "first_boardings"), assigned));
  assert.ok(close(sum(x.stops, "boardings"), sum(x.stops, "alightings")));
  assert.ok(close(sum(x.stops, "boardings"), sum(x.routes, "boardings")));
  assert.ok(close(sum(x.stops, "boardings"), x.pairs.reduce((a, p) => a + (p.rides ?? 0) * p.assigned, 0)));
  // twice the demand, twice the loads; waits of a whole headway never make a pair faster
  const twice = await peabiru.assignDemand(net, demand.map((r) => ({ ...r, trips: r.trips * 2 })), points, points, fs);
  assert.deepEqual(twice.segments.map((s) => s.load), x.segments.map((s) => s.load * 2));
  const random = await peabiru.assignDemand(net, demand, points, points, { ...fs, waitFactor: 1 });
  random.pairs.forEach((p, k) => {
    if (p.travel_time !== null && x.pairs[k].travel_time !== null) assert.ok(p.travel_time > x.pairs[k].travel_time);
  });
  // the same on workers
  const pool = await peabiru.buildNetwork({
    pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }], nThreads: 2,
  });
  try {
    assert.deepEqual(await peabiru.assignDemand(pool, demand, points, points, fs), x);
  } finally {
    pool.free?.();
  }
});

test("assignDemand: the same on workers as inline", async () => {
  const points = samplePoints();
  const demand = someDemand(points, 4);
  const inline = await sampleNetwork();
  const pool = await peabiru.buildNetwork({
    pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }], nThreads: 2,
  });
  try {
    const ref = await peabiru.assignDemand(inline, demand, points, points, OPTIONS);
    for (const nThreads of [1, 2, null]) {
      assert.deepEqual(await peabiru.assignDemand(pool, demand, points, points, { ...OPTIONS, nThreads }), ref);
    }
    const stopped = new AbortController();
    stopped.abort();
    await assert.rejects(peabiru.assignDemand(pool, demand, points, points, { ...OPTIONS, signal: stopped.signal }), { name: "AbortError" });
  } finally {
    pool.free?.();
  }
});

test("assignDemand: walkers, trips out of reach and points that are not routed", async () => {
  const net = await sampleNetwork();
  const points = samplePoints();
  const demand = someDemand(points, 3);
  const short = { ...OPTIONS, maxWalkTime: 8, maxTripDuration: 25 };
  const x = await peabiru.assignDemand(net, demand, points, points, short);
  assert.ok(sum(x.pairs, "unassigned") > 0 && sum(x.pairs, "direct") > 0);
  const walkers = x.pairs.filter((p) => p.assigned === 0).map((p) => ({ from_id: p.from_id, to_id: p.to_id, trips: p.trips }));
  const y = await peabiru.assignDemand(net, walkers, points, points, short);
  assert.deepEqual([y.segments, y.stops, y.routes], [[], [], []]);
  assert.ok(y.pairs.every((p) => p.assigned === 0 && p.travel_time === null));
  const empty = await peabiru.assignDemand(net, [], points, points, OPTIONS);
  assert.deepEqual(empty, { segments: [], stops: [], routes: [], pairs: [] });
  const zero = await peabiru.assignDemand(net, [{ ...demand[0], trips: 0 }], points, points, OPTIONS);
  assert.deepEqual([zero.pairs[0].assigned, zero.pairs[0].direct, zero.pairs[0].unassigned], [0, 0, 0]);
  // a point without coordinates is not routed: its demand is unassigned
  const lost = { id: points.id, lon: Array.from(points.lon), lat: Array.from(points.lat) };
  lost.lat[0] = null;
  const warnings = [];
  const r = await peabiru.assignDemand(net, [
    { from_id: lost.id[0], to_id: lost.id[9], trips: 3 }, { from_id: lost.id[5], to_id: lost.id[0], trips: 4 },
  ], lost, lost, { ...OPTIONS, onWarning: (m) => warnings.push(m) });
  assert.deepEqual(r.pairs.map((p) => p.unassigned), [3, 4]);
  assert.equal(warnings.filter((m) => /missing lon\/lat/.test(m)).length, 2);
});

test("assignDemand: arguments", async () => {
  const net = await sampleNetwork();
  const points = samplePoints();
  const demand = someDemand(points).slice(0, 20);
  const call = (d, more = {}) => peabiru.assignDemand(net, d, points, points, { ...OPTIONS, ...more });
  await assert.rejects(call(demand, { method: "capacity" }), { name: "RangeError", message: /"shortest" or "frequency_share"/ });
  await assert.rejects(call(demand, { waitFactor: 1 }), { name: "RangeError", message: /method "frequency_share"/ });
  await assert.rejects(call(demand, { method: "frequency_share", waitFactor: 0 }), /'waitFactor'/);
  await assert.rejects(call(demand, { method: "frequency_share", waitFactor: "a" }), { name: "TypeError", message: /'waitFactor'/ });
  await assert.rejects(call(demand, { method: "frequency_share", maxRides: 9 }), { name: "RangeError", message: /at most 8/ });
  await assert.rejects(call(demand, { method: 1 }), { name: "TypeError", message: /'method'/ });
  await assert.rejects(call(demand, { mode: "WALK" }), { name: "UnsupportedError", message: /alone/ });
  await assert.rejects(peabiru.assignDemand(net, demand, points, points, {}), /departureDatetime/);
  await assert.rejects(call(demand, { seed: 1 }), /unknown option 'seed'/);
  await assert.rejects(call("demand"), { name: "TypeError", message: /'demand'/ });
  await assert.rejects(call({ from_id: [], to_id: [] }), /missing elements \{'trips'\}/);
  await assert.rejects(call({ from_id: ["a"], to_id: ["b", "c"], trips: [1, 2] }), /same length/);
  await assert.rejects(call([{ ...demand[0], trips: "many" }]), { name: "TypeError", message: /demand\.trips/ });
  for (const bad of [-1, NaN, Infinity, null]) {
    const d = demand.map((r, i) => (i === 4 ? { ...r, trips: bad } : r));
    await assert.rejects(call(d), /row 5 is not/);
  }
  await assert.rejects(
    call(demand.map((r, i) => (i === 2 ? { ...r, to_id: "nowhere" } : r))),
    { name: "RangeError", message: "'demand.to_id' has 1 id(s) that are not in 'destinations.id': \"nowhere\"." },
  );
  await assert.rejects(call(demand.map((r, i) => (i === 2 ? { ...r, from_id: null } : r))), /demand\.from_id/);
  await assert.rejects(call([...demand, demand[3]]), /more than once \(row 21\)/);
  await assert.rejects(call(demand, { timeWindow: 0 }), /timeWindow/);
  await assert.rejects(call(demand, { maxRides: 0 }), /maxRides/);
  await assert.rejects(call(demand, { nThreads: 0 }), /nThreads/);
  await assert.rejects(call(demand, { departureDatetime: "2031-01-01 08:00:00" }), /no transit services/);
  // ids that are numbers are matched as text, as the points' are
  const numbered = { id: points.id.map((_, i) => i), lon: points.lon, lat: points.lat };
  const r = await peabiru.assignDemand(net, [{ from_id: 0, to_id: 20, trips: 1 }], numbered, numbered, { ...OPTIONS, onWarning: () => {} });
  assert.deepEqual([r.pairs[0].from_id, r.pairs[0].to_id], ["0", "20"]);
});

test("assignDemand: byTrip, the load of each trip", async () => {
  const net = await sampleNetwork();
  const points = samplePoints();
  const demand = someDemand(points, 4);
  const x = await peabiru.assignDemand(net, demand, points, points, OPTIONS);
  const y = await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, byTrip: true });
  assert.deepEqual(Object.keys(y), ["segments", "stops", "routes", "pairs", "trips"]);
  for (const t of ["segments", "stops", "routes", "pairs"]) assert.deepEqual(y[t], x[t]);
  assert.deepEqual(Object.keys(y.trips[0]), [
    "pattern", "route_id", "direction_id", "trip_id", "frequency_start", "stop_sequence", "from_stop_id", "to_stop_id", "departure", "load",
  ]);
  // summed over the trips, the segments
  const sums = new Map();
  for (const r of y.trips) {
    assert.ok(r.load > 0);
    const k = `${r.pattern} ${r.stop_sequence}`;
    sums.set(k, (sums.get(k) ?? 0) + r.load);
  }
  assert.equal(sums.size, x.segments.length);
  for (const s of x.segments) assert.ok(close(sums.get(`${s.pattern} ${s.stop_sequence}`), s.load));
  // the trips and their departures are those of the timetable
  const tp = await peabiru.transitPatterns(net, { stopTimes: true });
  const st = new Map(tp.stop_times.map((r) => [`${r.pattern} ${r.trip_id} ${r.stop_sequence}`, r.departure]));
  const periods = new Set(tp.frequencies.map((r) => `${r.pattern} ${r.trip_id} ${r.start}`));
  for (const r of y.trips) {
    assert.equal(st.get(`${r.pattern} ${r.trip_id} ${r.stop_sequence}`), r.departure);
    assert.ok(r.frequency_start === null || periods.has(`${r.pattern} ${r.trip_id} ${r.frequency_start}`));
  }
  assert.ok(y.trips.some((r) => r.frequency_start !== null));
  await assert.rejects(
    peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, method: "frequency_share", byTrip: true }),
    /'byTrip' is an option of method "shortest"/,
  );
  await assert.rejects(peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, byTrip: 1 }), /byTrip/);
});

test("assignDemand: the workers share out the work, and the tables are those of one", async () => {
  const points = samplePoints();
  const demand = someDemand(points, 3);
  const inline = await sampleNetwork();
  const input = () => ({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }] });
  const pool = await peabiru.buildNetwork({ ...input(), nThreads: 4 });
  try {
    for (const opts of [
      OPTIONS, { ...OPTIONS, byTrip: true }, { ...OPTIONS, method: "frequency_share", timeWindow: 30 },
      { ...OPTIONS, byTrip: true, capacity: 80 }, { ...OPTIONS, capacity: [{ mode: "SUBWAY", capacity: 1200 }, { mode: "RAIL", capacity: 1500 }] },
      { ...OPTIONS, method: "frequency_share", timeWindow: 30, capacity: 80 },
      // the limit runs on one worker whatever nThreads
      { ...OPTIONS, byTrip: true, capacity: 5, capacityLimit: true },
    ]) {
      const ref = await peabiru.assignDemand(inline, demand, points, points, opts);
      for (const nThreads of [1, 2, 3, null]) {
        assert.deepEqual(await peabiru.assignDemand(pool, demand, points, points, { ...opts, nThreads }), ref, `${opts.method} ${nThreads}`);
      }
      // fewer origins (or destinations) than workers
      const few = demand.slice(0, 2);
      assert.deepEqual(await peabiru.assignDemand(pool, few, points, points, opts), await peabiru.assignDemand(inline, few, points, points, opts));
    }
    // a scenario network, built on workers of its own
    const mods = [{ type: "scale_frequency", routeId: "CPTM L07", factor: 2 }, { type: "remove_trips", routeId: "CPTM L11", directionId: 1 }];
    const scInline = await peabiru.applyTransitScenario(inline, mods);
    const scPool = await peabiru.applyTransitScenario(pool, mods);
    try {
      assert.equal(scPool.workers, 4);
      const opts = { ...OPTIONS, byTrip: true };
      const ref = await peabiru.assignDemand(scInline, demand, points, points, opts);
      assert.deepEqual(await peabiru.assignDemand(scPool, demand, points, points, opts), ref);
      const tp = await peabiru.transitPatterns(scInline, { stopTimes: true });
      const st = new Set(tp.stop_times.map((r) => `${r.pattern} ${r.trip_id} ${r.stop_sequence}`));
      assert.ok(ref.trips.every((r) => st.has(`${r.pattern} ${r.trip_id} ${r.stop_sequence}`)));
    } finally {
      scInline.free();
      scPool.free();
    }
    // a call stopped half-way rejects with an AbortError, and the network routes on
    const all = [];
    for (const from of points.id) for (const to of points.id) if (from !== to) all.push({ from_id: from, to_id: to, trips: 1 });
    // (the first takes some 250 ms on four workers, the second some 60)
    for (const [method, after] of [["shortest", 20], ["frequency_share", 0]]) {
      const controller = new AbortController();
      const call = peabiru.assignDemand(pool, all, points, points, { ...OPTIONS, method, timeWindow: 120, signal: controller.signal });
      setTimeout(() => controller.abort(), after);
      await assert.rejects(call, (e) => e.name === "AbortError");
    }
    assert.deepEqual(await peabiru.assignDemand(pool, demand, points, points, OPTIONS), await peabiru.assignDemand(inline, demand, points, points, OPTIONS));
  } finally {
    pool.free();
  }
});

test("assignDemand: the load against the capacity of the vehicles", async () => {
  const net = await sampleNetwork();
  const points = samplePoints();
  const demand = someDemand(points, 4);
  const plain = await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, byTrip: true });
  const x = await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, byTrip: true, capacity: 80 });
  assert.deepEqual(Object.keys(x.segments[0]), [...Object.keys(plain.segments[0]), "capacity", "load_factor"]);
  assert.deepEqual(Object.keys(x.trips[0]), [...Object.keys(plain.trips[0]), "capacity", "load_factor"]);
  assert.deepEqual(Object.keys(x.routes[0]), [
    ...Object.keys(plain.routes[0]), "max_load_factor", "max_load_factor_from_stop_id", "max_load_factor_to_stop_id",
  ]);
  assert.deepEqual(x.stops, plain.stops);
  assert.deepEqual(x.pairs, plain.pairs);
  const strip = (rows, cols) => rows.map((r) => Object.fromEntries(Object.entries(r).filter(([k]) => !cols.includes(k))));
  assert.deepEqual(strip(x.segments, ["capacity", "load_factor"]), plain.segments);
  assert.deepEqual(strip(x.trips, ["capacity", "load_factor"]), plain.trips);
  for (const s of x.segments) {
    assert.ok(s.capacity >= 80 - 1e-9);
    assert.equal(s.load_factor, s.load / s.capacity);
  }
  for (const r of x.routes) {
    const own = x.segments.filter((s) => s.route_id === r.route_id && s.direction_id === r.direction_id);
    assert.ok(r.max_load_factor >= Math.max(...own.map((s) => s.load_factor)) - 1e-9);
  }
  // twice the capacity, half the factors
  const two = await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, capacity: 160 });
  assert.deepEqual(two.segments.map((s) => s.load_factor), x.segments.map((s) => s.load_factor / 2));
  // a table: a route in one direction, the trains by mode; the rest without capacity
  const route = x.routes[0];
  const table = [
    { route_id: route.route_id, direction_id: route.direction_id ?? null, capacity: 40 },
    { mode: "rail", capacity: 1500 },
  ];
  const y = await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, capacity: table });
  const cols = { route_id: table.map((r) => r.route_id ?? null), direction_id: table.map((r) => r.direction_id ?? null), mode: [null, "RAIL"], capacity: [40, 1500] };
  assert.deepEqual(await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, capacity: cols }), y);
  assert.ok(y.segments.some((s) => s.capacity === null && s.load_factor === null));
  assert.ok(y.routes.some((r) => r.max_load_factor === null && r.max_load_factor_from_stop_id === null));
  assert.ok(y.segments.filter((s) => s.route_id === route.route_id && s.direction_id === route.direction_id).every((s) => s.capacity > 0));

  const call = (capacity, more = {}) => peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, capacity, ...more });
  for (const bad of [0, -1, NaN, Infinity]) await assert.rejects(call(bad), { name: "RangeError", message: /'capacity'.*positive finite number/ });
  await assert.rejects(call("80"), { name: "TypeError", message: /'capacity'/ });
  await assert.rejects(call([{ route_id: "x", cap: 1 }]), /extra elements \{'cap'\}/);
  await assert.rejects(call({ route_id: ["x"] }), /must include 'capacity'/);
  await assert.rejects(call([]), /at least 1 row/);
  await assert.rejects(call([{ route_id: route.route_id, capacity: 0 }]), /row 1 is not/);
  await assert.rejects(call([{ route_id: route.route_id, capacity: "a" }]), { name: "TypeError" });
  await assert.rejects(call([{ mode: "PLANE", capacity: 1 }]), /'capacity.mode'.*row 1 is 'PLANE'/);
  await assert.rejects(call([{ route_id: route.route_id, direction_id: 2, capacity: 1 }]), /0, 1 or missing/);
  await assert.rejects(call([{ route_id: route.route_id, mode: "BUS", capacity: 1 }]), /row 1 has both/);
  await assert.rejects(call([{ capacity: 1, route_id: null }]), /row 1 has neither/);
  await assert.rejects(call([{ mode: "BUS", direction_id: 0, capacity: 1 }]), /both directions/);
  await assert.rejects(call([{ mode: "BUS", capacity: 1 }, { mode: "bus", capacity: 2 }]), /row 2 repeats/);
  await assert.rejects(call([{ route_id: "nowhere", capacity: 1 }]), /route_id 'nowhere' is not a route of the network/);
});

test("assignDemand: the capacity as a limit", async () => {
  const net = await sampleNetwork();
  const points = samplePoints();
  const demand = someDemand(points, 4);
  const plain = await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, byTrip: true, capacity: 5 });
  const x = await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, byTrip: true, capacity: 5, capacityLimit: true });
  for (const t of ["segments", "stops", "routes", "trips"]) {
    assert.deepEqual(Object.keys(x[t][0]), [...Object.keys(plain[t][0]), "denied_boardings", "denied_travellers"]);
    // each traveller refused counted once: never more than the refusals
    for (const r of x[t]) {
      assert.ok(r.denied_travellers <= r.denied_boardings * (1 + 1e-12) + 1e-12);
      assert.equal(r.denied_travellers === 0, r.denied_boardings === 0);
    }
  }
  assert.deepEqual(Object.keys(x.pairs[0]), [...Object.keys(plain.pairs[0]), "denied", "not_served", "extra_time"]);
  const sum = (rows, k) => rows.reduce((a, r) => a + r[k], 0);
  const total = sum(x.stops, "denied_boardings");
  assert.ok(total > 0);
  for (const t of ["segments", "routes", "trips"]) assert.ok(Math.abs(sum(x[t], "denied_boardings") - total) <= 1e-9 * total);
  assert.ok(sum(x.stops, "denied_travellers") >= sum(x.pairs, "denied") * (1 - 1e-12));
  for (const s of [...x.segments, ...x.trips]) assert.ok(s.load_factor <= 1 + 1e-9);
  for (const p of x.pairs) {
    assert.ok(p.not_served <= p.denied + 1e-9 && p.denied <= p.assigned + 1e-9);
    if (p.denied === 0 && p.assigned > 0) assert.equal(p.extra_time, 0);
  }
  // a limit nobody reaches: the tables without it, the new fields at 0
  const big = await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, capacity: 1e12, capacityLimit: true });
  const huge = await peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, capacity: 1e12 });
  const strip = (rows, cols) => rows.map((r) => Object.fromEntries(Object.entries(r).filter(([k]) => !cols.includes(k))));
  // (the capacity of a period counts whole vehicles in both)
  for (const t of ["segments", "stops", "routes"]) {
    assert.ok(big[t].every((r) => r.denied_boardings === 0 && r.denied_travellers === 0));
    assert.deepEqual(strip(big[t], ["denied_boardings", "denied_travellers"]), huge[t]);
  }
  for (const r of plain.trips) assert.ok(Math.abs(r.capacity / 5 - Math.round(r.capacity / 5)) <= 1e-9);
  assert.deepEqual(strip(big.pairs, ["denied", "not_served", "extra_time"]), huge.pairs);
  // the checks
  await assert.rejects(peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, capacityLimit: true }), { name: "RangeError", message: /give 'capacity'/ });
  await assert.rejects(
    peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, method: "frequency_share", capacity: 80, capacityLimit: true }),
    { name: "RangeError", message: /'capacityLimit' is an option of method "shortest"/ },
  );
  await assert.rejects(peabiru.assignDemand(net, demand, points, points, { ...OPTIONS, capacity: 80, capacityLimit: 1 }), /capacityLimit/);
});
