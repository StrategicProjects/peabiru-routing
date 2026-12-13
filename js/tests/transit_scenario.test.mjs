// applyTransitScenario(): a new network with the timetable changed, on
// the calling thread and on workers; the original stays as it was.

import assert from "node:assert/strict";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, sampleNetwork, samplePoints } from "./helpers.mjs";

const pts = samplePoints();
const DATE = "2019-05-13";
const MODS = [
  { type: "scale_frequency", routeId: "CPTM L07", factor: 2, start: "06:00", end: "10:00" },
  { type: "adjust_speed", routeId: "CPTM L10", factor: 1.2 },
  { type: "remove_trips", routeId: "CPTM L11", directionId: 1 },
];
const transit = { mode: ["WALK", "TRANSIT"], departureDatetime: DEPARTURE, timeWindow: 30, percentiles: [25, 50, 75], drawsPerMinute: 2, seed: 5 };

/** What a network gives, to compare with another's. */
async function probe(net) {
  return {
    summary: await peabiru.transitScenarioSummary(net),
    patterns: await peabiru.transitPatterns(net, { stopTimes: true }),
    supply: await peabiru.transitSupply(net, { date: DATE }),
    ttm: await peabiru.travelTimeMatrix(net, pts, pts, transit),
    info: net.info(),
  };
}

test("a scenario is a new network, and the original stays as it was", async () => {
  const net = await sampleNetwork();
  const before = await probe(net);
  assert.deepEqual(before.summary, []);
  const sc = await peabiru.applyTransitScenario(net, MODS);
  assert.ok(sc instanceof peabiru.Network && sc !== net);
  assert.equal(sc.workers, 0);
  assert.deepEqual(await probe(net), before);

  const after = await probe(sc);
  const s = after.summary;
  assert.deepEqual(Object.keys(s[0]), ["modification", "type", "route_id", "factor", "patterns", "stops_added", "trips_before", "trips_after", "departures_before", "departures_after"]);
  assert.deepEqual(s.map((r) => r.modification), [1, 2, 3]);
  assert.deepEqual(s.map((r) => r.type), ["scale_frequency", "adjust_speed", "remove_trips"]);
  assert.deepEqual(s.map((r) => r.route_id), ["CPTM L07", "CPTM L10", "CPTM L11"]);
  assert.deepEqual(s.map((r) => r.factor), [2, 1.2, null]);
  assert.deepEqual(s.map((r) => r.patterns), [2, 2, 1]);
  assert.ok(s[0].departures_after > s[0].departures_before);
  assert.equal(s[1].departures_after, s[1].departures_before);
  assert.equal(s[2].departures_after, 0);

  const row = (x, route, dir) => x.find((r) => r.route_id === route && r.direction_id === dir);
  const more = row(after.supply, "CPTM L07", 0).trips - row(before.supply, "CPTM L07", 0).trips;
  assert.ok(more > 0);
  assert.equal(2 * more, s[0].departures_after - s[0].departures_before);
  assert.ok(Math.abs(row(after.supply, "CPTM L10", 0).running_time_median - row(before.supply, "CPTM L10", 0).running_time_median / 1.2) < 1e-9);
  assert.equal(row(after.supply, "CPTM L11", 1), undefined);
  assert.equal(row(after.supply, "CPTM L11", 0).trips, row(before.supply, "CPTM L11", 0).trips);
  const others = (x) => x.filter((r) => !["CPTM L07", "CPTM L10", "CPTM L11"].includes(r.route_id));
  assert.deepEqual(others(after.supply), others(before.supply));
  // patterns keep their numbers; one left without trips has no direction
  assert.deepEqual(after.patterns.patterns.map((p) => [p.pattern, p.route_id]), before.patterns.patterns.map((p) => [p.pattern, p.route_id]));
  const empty = after.patterns.patterns.filter((p) => p.n_trips === 0);
  assert.deepEqual(empty.map((p) => [p.route_id, p.direction_id]), [["CPTM L11", null]]);

  // a scenario of a scenario, and the scenario kept as bytes
  const steps = await peabiru.applyTransitScenario(await peabiru.applyTransitScenario(net, MODS.slice(0, 2)), MODS[2]);
  assert.deepEqual(await probe(steps), after);
  const loaded = await peabiru.loadNetwork(await sc.toBytes());
  assert.deepEqual(await probe(loaded), after);
  loaded.free();
  steps.free();

  // freed on its own
  sc.free();
  await assert.rejects(() => peabiru.transitScenarioSummary(sc), /was freed/);
  assert.deepEqual(await probe(net), before);
});

test("a scenario that changes nothing routes as the original, and one that speeds every route up is faster", async () => {
  const net = await sampleNetwork();
  const base = await peabiru.travelTimeMatrix(net, pts, pts, transit);
  const same = await peabiru.applyTransitScenario(net, [
    { type: "scale_frequency", routeId: "CPTM L07", factor: 1 },
    { type: "adjust_speed", routeId: ["CPTM L10"], factor: 1 },
  ]);
  assert.deepEqual(await peabiru.travelTimeMatrix(same, pts, pts, transit), base);
  assert.deepEqual(await peabiru.transitPatterns(same, { stopTimes: true }), await peabiru.transitPatterns(net, { stopTimes: true }));
  same.free();
  const empty = await peabiru.applyTransitScenario(net, []);
  assert.ok(empty !== net);
  assert.deepEqual(await peabiru.travelTimeMatrix(empty, pts, pts, transit), base);
  assert.deepEqual(await peabiru.transitScenarioSummary(empty), []);
  empty.free();

  const routes = [...new Set((await peabiru.transitPatterns(net)).patterns.map((p) => p.route_id))];
  const fast = await peabiru.applyTransitScenario(net, { type: "adjust_speed", routeId: routes, factor: 2 });
  const quick = await peabiru.travelTimeMatrix(fast, pts, pts, transit);
  const key = (m, i) => `${m.from_id[i]}|${m.to_id[i]}`;
  const was = new Map(base.from_id.map((_, i) => [key(base, i), base.travel_time_p50[i]]));
  let less = 0;
  quick.from_id.forEach((_, i) => {
    const b = was.get(key(quick, i));
    if (b === undefined) return;
    assert.ok(quick.travel_time_p50[i] <= b);
    if (quick.travel_time_p50[i] < b) less++;
  });
  assert.ok(less > 0);
  const it = await peabiru.detailedItineraries(fast, { id: pts.id.slice(0, 4), lon: pts.lon.slice(0, 4), lat: pts.lat.slice(0, 4) }, { id: pts.id.slice(4, 8), lon: pts.lon.slice(4, 8), lat: pts.lat.slice(4, 8) }, { mode: ["WALK", "TRANSIT"], departureDatetime: DEPARTURE, dropGeometry: true, onWarning: () => {} });
  assert.ok(it.length > 0);
  fast.free();
});

test("a scenario of a network with workers has workers of its own and gives the same results", async () => {
  const net = await sampleNetwork();
  const inline = await peabiru.applyTransitScenario(net, MODS);
  const expected = await probe(inline);
  inline.free();
  const pooled = await peabiru.loadNetwork(await net.toBytes(), { nThreads: 2 });
  assert.equal(pooled.workers, 2);
  const before = await probe(pooled);
  const sc = await peabiru.applyTransitScenario(pooled, MODS);
  assert.equal(sc.workers, 2);
  assert.deepEqual(await probe(sc), expected);
  assert.deepEqual(await probe(pooled), before);
  await assert.rejects(() => peabiru.applyTransitScenario(pooled, { type: "remove_trips", routeId: "nope" }), /modification 1 \(remove_trips\): the network has no route with the route_id 'nope'/);
  // the original freed, the scenario still routes
  pooled.free();
  assert.deepEqual(await probe(sc), expected);
  sc.free();
});

test("applyTransitScenario refuses what it cannot apply", async () => {
  const net = await sampleNetwork();
  const bad = [
    [null, TypeError, /'modifications' must be an object/],
    [["CPTM L07"], TypeError, /'modifications\[0\]' must be an object/],
    [{ type: "remove_trips", routeId: "A", route_id: "A" }, TypeError, /'routeId' and 'route_id' are two spellings of the same key/],
    [{ type: "remove_trips", route_id: "A", routeId: undefined }, TypeError, /'route_id' and 'routeId' are two spellings/],
    [{ type: "remove_trips", route_id: "A", direction_id: 1, directionId: 1 }, TypeError, /'direction_id' and 'directionId'/],
    [{ type: "remove_trips", route_id: "A", routeID: "A" }, TypeError, /unknown key 'routeID'/],
    [{ type: "remove_trips", route_id: "A", route: "A" }, TypeError, /unknown key 'route'/],
    [{ type: "remove_trips", route_id: "A", Type: "x" }, TypeError, /unknown key 'Type'/],
    [{ type: "remove_trips", route_id: 7 }, TypeError, /'modifications\.route_id' must be a string/],
    [{ type: "remove_trips", route_id: "A", direction_id: 2 }, RangeError, /direction_id' must be 0 or 1/],
    [{ type: "remove_trips", route_id: "A", trip_id: 3 }, TypeError, /trip_id/],
    [{ type: "adjust_speed", route_id: "A", factor: 2, from_stop_id: "f:1" }, RangeError, /'from_stop_id' and 'toStopId' must be given together/],
    [{ type: "scale_frequency", route_id: "A", factor: 2, from_stop_id: "f:1", to_stop_id: "f:2" }, TypeError, /only adjust_speed and reroute take 'from_stop_id'/],
    [{ type: "close", routeId: "A" }, RangeError, /type/],
    [{ type: "remove_trips" }, TypeError, /routeId/],
    [{ type: "remove_trips", routeId: [] }, TypeError, /routeId/],
    [{ type: "remove_trips", routeId: 7 }, TypeError, /routeId/],
    [{ type: "remove_trips", routeId: "A", factor: 2 }, TypeError, /takes no factor/],
    [{ type: "scale_frequency", routeId: "A" }, RangeError, /factor/],
    [{ type: "scale_frequency", routeId: "A", factor: 0 }, RangeError, /positive/],
    [{ type: "adjust_speed", routeId: "A", factor: Infinity }, RangeError, /positive/],
    [{ type: "remove_trips", routeId: "A", directionId: 2 }, RangeError, /directionId/],
    [{ type: "remove_trips", routeId: "A", pattern: -1 }, RangeError, /pattern/],
    [{ type: "remove_trips", routeId: "A", pattern: [1.5] }, RangeError, /pattern/],
    [{ type: "remove_trips", routeId: "A", tripId: 3 }, TypeError, /tripId/],
    [{ type: "remove_trips", routeId: "A", start: "6h" }, RangeError, /time of day/],
    [{ type: "remove_trips", routeId: "A", end: 3600 }, RangeError, /time of day/],
    [{ type: "remove_trips", routeId: "A", start: "09:00", end: "09:00" }, RangeError, /before/],
    [{ type: "adjust_speed", routeId: "A", factor: 2, fromStopId: "f:1" }, RangeError, /together/],
    [{ type: "scale_frequency", routeId: "A", factor: 2, fromStopId: "f:1", toStopId: "f:2" }, TypeError, /only adjust_speed/],
  ];
  for (const [m, kind, text] of bad) {
    await assert.rejects(() => peabiru.applyTransitScenario(net, m), (e) => e instanceof kind && text.test(e.message), JSON.stringify(m));
  }
  await assert.rejects(() => peabiru.applyTransitScenario({}, MODS), /peabiru Network/);
  await assert.rejects(() => peabiru.transitScenarioSummary({}), /peabiru Network/);
  await assert.rejects(() => peabiru.applyTransitScenario(net, MODS, { nThreads: 2 }), /unknown option/);
  const engine = [
    [{ type: "remove_trips", routeId: "nope" }, /modification 1 \(remove_trips\): the network has no route with the route_id 'nope'/],
    [[MODS[1], { type: "remove_trips", routeId: "CPTM L07", pattern: 0 }], /modification 2 \(remove_trips\)/],
    [{ type: "remove_trips", routeId: "CPTM L07", tripId: "nope" }, /trip_id/],
    [{ type: "remove_trips", routeId: "CPTM L07", start: "03:00", end: "03:10" }, /from 03:00:00 to 03:10:00/],
    [{ type: "adjust_speed", routeId: "CPTM L07", factor: 2, fromStopId: "x:1", toStopId: "x:2" }, /stop/],
  ];
  for (const [m, text] of engine) await assert.rejects(() => peabiru.applyTransitScenario(net, m), text);
});

test("the keys of the command line's scenario file are accepted", async () => {
  const net = await sampleNetwork();
  const tables = async (mods) => {
    const sc = await peabiru.applyTransitScenario(net, mods);
    try {
      return await probe(sc);
    } finally {
      sc.free();
    }
  };
  const expected = await tables(MODS);
  // the same scenario in the other spelling, and in a mix of the two
  const snake = [
    { type: "scale_frequency", route_id: "CPTM L07", factor: 2, start: "06:00", end: "10:00" },
    { type: "adjust_speed", route_id: "CPTM L10", factor: 1.2 },
    { type: "remove_trips", route_id: "CPTM L11", direction_id: 1 },
  ];
  assert.deepEqual(await tables(snake), expected);
  assert.deepEqual(await tables([MODS[0], snake[1], { type: "remove_trips", routeId: "CPTM L11", direction_id: 1 }]), expected);
  // a file written for `peabiru --transit-scenario` (that of the tests of the command line)
  const file = `[
  {"type": "scale_frequency", "route_id": "CPTM L07", "factor": 2,
   "start": "06:00", "end": "10:00"},
  {"type": "adjust_speed", "route_id": ["CPTM L10"], "factor": 1.2},
  {"type": "remove_trips", "route_id": "CPTM L11", "direction_id": 1}
]`;
  assert.deepEqual(await tables(JSON.parse(file)), expected);

  // every key that has two spellings: a stretch and the trips of a pattern
  const { patterns, pattern_stops: stops, trips } = await peabiru.transitPatterns(net);
  const p = patterns.find((r) => r.route_id === "CPTM L07" && r.direction_id === 0).pattern;
  const of = stops.filter((r) => r.pattern === p);
  const [from, to] = [of[1].stop_id, of[of.length - 2].stop_id];
  const trip = trips.find((r) => r.pattern === p).trip_id;
  const camel = { type: "adjust_speed", routeId: "CPTM L07", factor: 1.5, directionId: 0, pattern: p, tripId: trip, fromStopId: from, toStopId: to };
  const other = { type: "adjust_speed", route_id: "CPTM L07", factor: 1.5, direction_id: 0, pattern: p, trip_id: trip, from_stop_id: from, to_stop_id: to };
  const stretch = await tables(camel);
  assert.deepEqual(await tables(other), stretch);
  assert.notDeepEqual(stretch.patterns, (await probe(net)).patterns);
  // the engine's refusals are the same
  await assert.rejects(() => peabiru.applyTransitScenario(net, { type: "remove_trips", route_id: "nope" }), /modification 1 \(remove_trips\): the network has no route with the route_id 'nope'/);
});

// New stops, new routes and trips sent another way

const [A, B, C, D] = ["spo_gtfs:800016549", "spo_gtfs:800016590", "spo_gtfs:670012731", "spo_gtfs:800015053"];
const HEADWAYS = [
  { start: "06:00", end: "09:00", headway: 600 },
  { start: "09:00", end: "20:00", headway: 1200 },
];
const LINES = [
  { type: "add_stops", stops: [{ stopId: "new:1", lat: -23.54365, lon: -46.63264, stopName: "New stop" }] },
  { type: "add_route", routeId: "N1", stops: [A, "new:1", D], headways: HEADWAYS, speed: 20, routeShortName: "N1" },
  { type: "reroute", routeId: "2002-10", fromStopId: B, toStopId: C, via: ["new:1"], times: [90, 120], dwell: 15, start: "12:00", end: "18:00" },
];

test("new stops, routes and ways are in the network of the scenario", async () => {
  const net = await sampleNetwork();
  const before = await probe(net);
  const sc = await peabiru.applyTransitScenario(net, LINES);
  assert.deepEqual(await probe(net), before);
  const after = await probe(sc);
  const s = after.summary;
  assert.deepEqual(s.map((r) => r.type), ["add_stops", "add_route", "reroute"]);
  assert.deepEqual(s.map((r) => r.route_id), ["", "N1", "2002-10"]);
  assert.deepEqual(s.map((r) => r.stops_added), [1, 0, 0]);
  assert.deepEqual(s.map((r) => r.patterns), [0, 1, 1]);
  assert.deepEqual(s.map((r) => r.factor), [null, null, null]);
  assert.deepEqual(s.map((r) => [r.departures_before, r.departures_after]), [[0, 0], [0, 51], [58, 58]]);

  const t = after.patterns;
  const n = before.patterns.patterns.length;
  assert.equal(t.patterns.length, n + 2);
  assert.deepEqual(t.patterns.slice(0, n), before.patterns.patterns);
  assert.deepEqual(t.patterns.slice(n).map((p) => [p.route_id, p.mode, p.n_stops]), [["N1", "BUS", 3], ["2002-10", "BUS", 21]]);
  const line = t.pattern_stops.filter((r) => r.pattern === n);
  assert.deepEqual(line.map((r) => r.stop_id), [A, "new:1", D]);
  assert.equal(line[0].shape_dist, 0);
  const times = t.stop_times.filter((r) => r.trip_id === "N1:1");
  // 20 km/h along the streets
  times.forEach((r, i) => assert.ok(r.arrival === r.departure && Math.abs(r.arrival - line[i].shape_dist * 3.6 / 20) < 1.5));
  const trip = t.trips.find((r) => r.trip_id === "N1:1");
  assert.equal(trip.service_id, "peabiru:every_day");
  assert.deepEqual(t.frequencies.filter((r) => r.trip_id === "N1:1").map((r) => [r.start, r.end, r.headway, r.exact_times]), [[21600, 32400, 600, false], [32400, 72000, 1200, false]]);
  const way = t.pattern_stops.filter((r) => r.pattern === n + 1).map((r) => r.stop_id);
  const old = before.patterns.pattern_stops.filter((r) => r.pattern === 0).map((r) => r.stop_id);
  assert.deepEqual(way, [...old.slice(0, 3), "new:1", ...old.slice(5)]);
  const moved = t.stop_times.filter((r) => r.trip_id === "2002-10-0:r1");
  const kept = t.stop_times.filter((r) => r.trip_id === "2002-10-0");
  assert.deepEqual([moved[3].arrival, moved[3].departure, moved[4].arrival], [kept[2].departure + 90, kept[2].departure + 105, kept[2].departure + 225]);
  const inside = t.frequencies.filter((r) => r.trip_id === "2002-10-0:r1");
  assert.ok(inside.length > 0 && inside.every((r) => r.start >= 43200 && r.end <= 64800));
  const row = after.supply.find((r) => r.route_id === "N1");
  assert.deepEqual([row.trips, row.first_departure, row.last_departure], [51, 21600, 70800]);
  const stops = (await peabiru.transitNetworkToSf(sc)).stops.features;
  const last = stops[stops.length - 1].properties;
  assert.deepEqual([last.stop_id, last.stop_name, last.linked_to_street], ["new:1", "New stop", true]);
  assert.notDeepEqual(after.ttm, before.ttm);

  // kept by toBytes(), and a scenario on it
  const copy = await peabiru.loadNetwork(await sc.toBytes());
  assert.deepEqual(await probe(copy), after);
  copy.free();
  const more = await peabiru.applyTransitScenario(sc, [
    { type: "scale_frequency", routeId: "N1", factor: 2 },
    { type: "add_route", routeId: "N2", stops: [D, "new:1", A], headways: HEADWAYS.slice(0, 1), times: [200, 300], dwell: 30, mode: "TRAM", directionId: 1, serviceId: "USD" },
  ]);
  const rows = await peabiru.transitScenarioSummary(more);
  assert.equal(rows.length, 5);
  assert.equal(rows[3].departures_after, 102);
  const back = (await peabiru.transitPatterns(more, { stopTimes: true })).stop_times.filter((r) => r.trip_id === "N2:1");
  assert.deepEqual(back.map((r) => [r.arrival, r.departure]), [[0, 0], [200, 230], [530, 530]]);
  more.free();
  sc.free();
});

test("new stops, routes and ways on a network with workers", async () => {
  const net = await sampleNetwork();
  const sc = await peabiru.applyTransitScenario(net, LINES);
  const expected = await probe(sc);
  sc.free();
  const pooled = await peabiru.loadNetwork(await net.toBytes(), { nThreads: 2 });
  const on = await peabiru.applyTransitScenario(pooled, LINES);
  assert.equal(on.workers, 2);
  assert.deepEqual(await probe(on), expected);
  on.free();
  pooled.free();
});

test("stops, routes and ways that cannot be applied are errors", async () => {
  const net = await sampleNetwork();
  const route = (more) => ({ type: "add_route", routeId: "N", stops: [A, D], headways: HEADWAYS, speed: 20, ...more });
  const way = (more) => ({ type: "reroute", routeId: "R", fromStopId: "a", toStopId: "b", speed: 20, ...more });
  const stop = (more) => ({ type: "add_stops", stops: [{ stopId: "n", lat: 1, lon: 2, ...more }] });
  const bad = [
    [{ type: "add_stops" }, TypeError, /stops' must be an array of objects/],
    [{ type: "add_stops", stops: [] }, TypeError, /stops' must be an array of objects/],
    [{ type: "add_stops", stops: [{ stopId: "n", lat: 1, lon: 2 }], routeId: "A" }, TypeError, /add_stops takes no 'routeId'/],
    [stop({ stopId: 3 }), TypeError, /stops\[0\].stopId/],
    [stop({ lat: 91 }), RangeError, /stops\[0\].lat/],
    [stop({ lon: NaN }), RangeError, /stops\[0\].lon/],
    [stop({ stopName: 3 }), TypeError, /stopName/],
    [stop({ name: "x" }), TypeError, /unknown key 'name'/],
    [{ type: "add_stops", stops: [{ stopId: "n", lat: 1, lon: 2 }, { stopId: "n", lat: 1, lon: 2 }] }, RangeError, /once/],
    [route({ routeId: ["N", "M"] }), TypeError, /routeId' must be a string/],
    [route({ stops: [A] }), TypeError, /at least 2/],
    [route({ headways: undefined }), TypeError, /headways' must be an array of objects/],
    [route({ headways: [{ start: "06:00", end: "07:00" }] }), RangeError, /headway' must be a whole number/],
    [route({ headways: [{ start: "07:00", end: "07:00", headway: 60 }] }), RangeError, /before/],
    [route({ headways: [{ start: "6", end: "07:00", headway: 60 }] }), RangeError, /time of day/],
    [route({ headways: [{ start: "06:00", end: "07:00", headway: 60, every: 1 }] }), TypeError, /unknown key 'every'/],
    [route({ speed: undefined }), RangeError, /one of the two/],
    [route({ times: [60] }), RangeError, /one of the two/],
    [route({ speed: 0 }), RangeError, /positive/],
    [route({ speed: undefined, times: [60, 60] }), RangeError, /1, not 2/],
    [route({ speed: undefined, times: [0] }), RangeError, /above 0/],
    [route({ mode: "BOAT" }), RangeError, /mode/],
    [route({ dwell: -1 }), RangeError, /dwell/],
    [route({ directionId: 2 }), RangeError, /directionId/],
    [route({ serviceId: 3 }), TypeError, /serviceId/],
    [route({ start: "06:00" }), TypeError, /add_route takes no 'start'/],
    [route({ factor: 2 }), TypeError, /add_route takes no 'factor'/],
    [way({ toStopId: undefined }), TypeError, /needs 'fromStopId' and 'toStopId'/],
    [way({ speed: undefined }), RangeError, /one of the two/],
    [way({ via: ["c"], speed: undefined, times: [60] }), RangeError, /2, not 1/],
    [way({ via: "c" }), TypeError, /via/],
    [way({ start: "09:00", end: "08:00" }), RangeError, /before/],
    [way({ headways: HEADWAYS }), TypeError, /reroute takes no 'headways'/],
    [{ type: "remove_trips", routeId: "A", via: ["c"] }, TypeError, /remove_trips takes no 'via'/],
  ];
  for (const [m, kind, text] of bad) {
    await assert.rejects(() => peabiru.applyTransitScenario(net, m), (e) => e instanceof kind && text.test(e.message), JSON.stringify(m));
  }
  const engine = [
    [LINES[1], /modification 1 \(add_route\): the network has no stop with the stop_id 'new:1'/],
    [[LINES[0], LINES[0]], /modification 2 \(add_stops\): the network already has a stop with the stop_id 'new:1'/],
    [{ type: "add_stops", stops: [{ stopId: "far", lat: 10.5, lon: -46.6 }] }, /stop 'far' .* has no street that can be walked/],
    [route({ routeId: "CPTM L07", speed: undefined, times: [60] }), /already has a route with the route_id 'CPTM L07'/],
    [route({ speed: undefined, times: [60], headways: [...HEADWAYS, { start: "08:00", end: "10:00", headway: 60 }] }), /overlap/],
    [route({ speed: undefined, times: [60], serviceId: "nope" }), /no service with the service_id 'nope'/],
    [{ type: "reroute", routeId: "2002-10", fromStopId: C, toStopId: B, speed: 20 }, /no pattern of the trips selected calls at/],
  ];
  for (const [m, text] of engine) await assert.rejects(() => peabiru.applyTransitScenario(net, m), text);
});

test("a scenario file of the command line with new stops, a route and a way", async () => {
  const net = await sampleNetwork();
  const file = JSON.parse(`[
    {"type": "add_stops", "stops": [{"stop_id": "new:1", "lat": -23.54365, "lon": -46.63264, "stop_name": "New stop"}]},
    {"type": "add_route", "route_id": "N1", "route_short_name": "N1", "stops": ["${A}", "new:1", "${D}"],
     "headways": [{"start": "06:00", "end": "20:00", "headway": 600}], "speed": 20}
  ]`);
  const camel = [
    { type: "add_stops", stops: [{ stopId: "new:1", lat: -23.54365, lon: -46.63264, stopName: "New stop" }] },
    { type: "add_route", routeId: "N1", routeShortName: "N1", stops: [A, "new:1", D], headways: [{ start: "06:00", end: "20:00", headway: 600 }], speed: 20 },
  ];
  const a = await peabiru.applyTransitScenario(net, file);
  const b = await peabiru.applyTransitScenario(net, camel);
  assert.deepEqual(await peabiru.transitScenarioSummary(a), await peabiru.transitScenarioSummary(b));
  assert.deepEqual(await peabiru.transitPatterns(a), await peabiru.transitPatterns(b));
  a.free();
  b.free();
  await assert.rejects(
    () => peabiru.applyTransitScenario(net, { type: "add_stops", stops: [{ stopId: "x", stop_id: "x", lat: 0, lon: 0 }] }),
    /two spellings/,
  );
  await assert.rejects(
    () => peabiru.applyTransitScenario(net, { type: "add_route", routeId: "N1", route_id: "N1", stops: [A, D], headways: [], speed: 20 }),
    /two spellings/,
  );
});
