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
  assert.deepEqual(Object.keys(s[0]), ["modification", "type", "route_id", "factor", "patterns", "trips_before", "trips_after", "departures_before", "departures_after"]);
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
    [{ type: "scale_frequency", route_id: "A", factor: 2, from_stop_id: "f:1", to_stop_id: "f:2" }, TypeError, /only adjust_speed takes 'from_stop_id'/],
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
