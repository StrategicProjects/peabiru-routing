// The options that are counts or whole numbers, with the table of values
// that r/tests/testthat/test-whole_numbers.R and
// python/tests/test_whole_numbers.py try too: one rule in the three packages.
// A number as close to a whole one as the square root of the machine epsilon
// is that whole number, whichever side it is on; any other value is an error
// that names the option.

import { test } from "node:test";
import assert from "node:assert/strict";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, sampleNetwork, samplePoints } from "./helpers.mjs";

const REFUSED = [2.5, 2.7, -0.4, null, NaN, "3", true];
const NEAR = 1e-9;
// Infinity is no limit for these, and an error for the others
const WITHOUT_LIMIT = ["maxWalkTime", "maxBikeTime", "maxCarTime", "nThreads", "maxOptions"];
// null is the default of these, or all the workers
const NULL_IS_GIVEN = ["seed", "cutoffs", "decayValue", "nThreads"];
const quiet = { onWarning() {} };

const rows = (pts, a, b) => Object.fromEntries(Object.entries(pts).map(([k, v]) => [k, v.slice(a, b)]));

async function cases() {
  const network = await sampleNetwork();
  const named = await peabiru.buildNetwork({ pbf: read("spo_osm.pbf"), streetNames: true });
  const pts = rows(samplePoints(), 0, 3);
  const transit = { mode: ["WALK", "TRANSIT"], departureDatetime: DEPARTURE, maxTripDuration: 30, ...quiet };
  const limits = { maxWalkTime: 20, maxBikeTime: 20, maxCarTime: 20, maxTripDuration: 29, maxRides: 2, maxLts: 3, nThreads: 2 };
  const { maxTripDuration, ...noTrip } = limits;
  const window = { timeWindow: 5 };
  const draws = { drawsPerMinute: 3, seed: 7 };
  const seed = { seed: 1 };
  const fareStructure = await peabiru.setupFareStructure(network, 4);
  const demand = { from_id: [pts.id[0]], to_id: [pts.id[1]], trips: [1] };
  const places = { demandColname: "population", cutoff: 10, ...quiet };
  return {
    done: () => named.free(),
    list: [
      ["travelTimeMatrix", [network, pts, pts], { ...transit, ...seed }, { ...limits, ...window, ...draws, percentiles: 50 }],
      ["expandedTravelTimeMatrix", [network, pts, pts], { ...transit, ...seed }, { ...limits, ...window, ...draws }],
      ["arrivalTravelTimeMatrix", [network, pts, pts], { mode: transit.mode, arrivalDatetime: DEPARTURE, ...seed, ...quiet }, { ...limits, ...draws }],
      ["accessibility", [network, pts, pts],
        { ...transit, ...seed, opportunitiesColnames: "jobs", cutoffs: 20, decayFunction: "linear", decayValue: 5 },
        { ...limits, ...window, ...draws, percentiles: 50, cutoffs: 20, decayValue: 10 }],
      ["paretoFrontier", [network, pts, pts], { ...transit, ...seed, fareStructure, fareCutoffs: [0, 4] }, { ...limits, ...window, seed: 7, percentiles: 50 }],
      ["isochrone", [network, rows(pts, 0, 1)], { mode: transit.mode, departureDatetime: DEPARTURE, cutoffs: 20, ...seed, ...quiet },
        { ...noTrip, ...window, ...draws, percentiles: 50, zoom: 10 }],
      ["detailedItineraries", [network, pts, pts], transit, { ...limits, ...window, suboptimalMinutes: 0 }],
      ["tripOptions", [network, pts, pts], transit, { ...limits, ...window, maxOptions: 3, walkResolution: 2 }],
      ["assignDemand", [network, demand, pts, pts], transit, { ...limits, ...window }],
      ["locateFacilities", [network, pts, pts], places, { nFacilities: 2, percentile: 50, maxTripDuration: 29, nThreads: 2 }],
      ["floatingCatchment", [network, pts, pts], { ...places, supplyColname: "jobs" }, { percentile: 50, maxTripDuration: 29 }],
      ["allocateBudget", [{ group: ["a", "b"], marginal: [3, 2] }], {}, { budget: 2 }],
      ["transitSupply", [network], { date: "2019-05-13", ...quiet }, { layover: 120 }],
      ["transitVehicles", [network], { date: "2019-05-13", ...quiet }, { layover: 120, resolution: 60 }],
      ["drivingDirections", [named, pts, pts], quiet, { maxCarTime: 8, maxTripDuration: 9, nThreads: 2 }],
      ["matchTrace", [network, { lon: pts.lon, lat: pts.lat }], quiet, { nThreads: 2 }],
    ],
  };
}

const names = (key) => (e) => e.message.includes(key);

test("whole-number options are rounded when near one and refused otherwise", async () => {
  const { list, done } = await cases();
  for (const [name, args, given, whole] of list) {
    const run = async (key, value) => peabiru[name](...args, { ...given, [key]: value });
    for (const [key, n] of Object.entries(whole)) {
      const expected = await run(key, n);
      for (const value of [n - NEAR, n + NEAR]) {
        assert.deepEqual(await run(key, value), expected, `${name} ${key} ${value}`);
      }
      for (const value of [...REFUSED, ...(WITHOUT_LIMIT.includes(key) ? [] : [Infinity])]) {
        if (value === null && (NULL_IS_GIVEN.includes(key) || (name === "isochrone" && key === "percentiles") ||
          (key === "maxTripDuration" && "demandColname" in given))) continue;
        await assert.rejects(() => run(key, value), names(key), `${name} ${key} ${value}`);
      }
    }
  }
  done();
});

test("the ids of streetEdges() and the workers of a network follow the same rule", async () => {
  const network = await sampleNetwork();
  const edges = await peabiru.streetEdges(network, [3, 7], quiet);
  assert.deepEqual(await peabiru.streetEdges(network, [3 - NEAR, 7 + NEAR], quiet), edges);
  for (const value of [...REFUSED, Infinity]) await assert.rejects(() => peabiru.streetEdges(network, [value], quiet), names("edgeIds"));
  const one = await peabiru.buildNetwork({ pbf: read("spo_osm.pbf"), nThreads: 1 - NEAR });
  assert.equal(one.workers, 0);
  one.free();
  for (const value of REFUSED.filter((v) => v !== null)) {
    await assert.rejects(() => peabiru.buildNetwork({ pbf: read("spo_osm.pbf"), nThreads: value }), names("nThreads"));
  }
});

test("a cutoff of an isochrone near a whole number of minutes is that number", async () => {
  const network = await sampleNetwork();
  const area = async (cutoff) => {
    const r = await peabiru.isochrone(network, rows(samplePoints(), 0, 1), { mode: "WALK", cutoffs: cutoff, polygonOutput: false, ...quiet });
    return r.features;
  };
  // 0.29 * 100 is 28.999999999999996
  assert.deepEqual(await area(0.29 * 100), await area(29));
  assert.notEqual((await area(28)).length, (await area(29)).length);
});

test("whole numbers of transit scenarios follow the same rule", async () => {
  const network = await sampleNetwork();
  const { routes } = { routes: (await peabiru.transitPatterns(network, quiet)).patterns };
  const { route_id: routeId, pattern } = Array.isArray(routes) ? routes[0] : { route_id: routes.route_id[0], pattern: routes.pattern[0] };
  const summary = async (m) => {
    const net = await peabiru.applyTransitScenario(network, m, quiet);
    const out = await peabiru.transitPatterns(net, { stopTimes: true, ...quiet });
    net.free();
    return out;
  };
  const scale = (p) => ({ type: "scale_frequency", routeId, factor: 2, pattern: p });
  const expected = await summary(scale(pattern));
  for (const d of [-NEAR, NEAR]) assert.deepEqual(await summary(scale([pattern + d, pattern])), expected);
  const stops = (await peabiru.transitPatterns(network, { ...quiet })).pattern_stops;
  const ids = Array.isArray(stops) ? [stops[0].stop_id, stops[1].stop_id] : Array.from(stops.stop_id).slice(0, 2);
  const route = (times, dwell, headway) => ({
    type: "add_route", routeId: "N", stops: ids, times: [times], dwell, headways: [{ start: "06:00", end: "09:00", headway }],
  });
  const line = await summary(route(60, 20, 600));
  for (const d of [-NEAR, NEAR]) assert.deepEqual(await summary(route(60 + d, 20 + d, 600 + d)), line);
  for (const value of [...REFUSED, Infinity]) {
    await assert.rejects(() => summary(route(value, 20, 600)), names("times"));
    if (value !== null) await assert.rejects(() => summary(route(60, value, 600)), names("dwell"));
    await assert.rejects(() => summary(route(60, 20, value)), names("headway"));
    if (value !== null) await assert.rejects(() => summary(scale(value)), names("pattern"));
  }
});
