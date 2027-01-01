// An option that is one value refuses it inside an array or a typed array,
// and names the option: for JavaScript [false] is true, and [0] is no zero.
// python/tests/test_single_values.py has the same rule.

import { test } from "node:test";
import assert from "node:assert/strict";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, sampleNetwork, samplePoints } from "./helpers.mjs";

const quiet = { onWarning() {} };
const rows = (pts, a, b) => Object.fromEntries(Object.entries(pts).map(([k, v]) => [k, v.slice(a, b)]));

const STREET = { maxWalkTime: 10, walkSpeed: 3.6, nThreads: 1, verbose: false, progress: false, maxTripDuration: 30 };
const ROUTED = {
  ...STREET, modeEgress: "WALK", departureDatetime: DEPARTURE, timeWindow: 5, maxBikeTime: 10, maxCarTime: 10,
  bikeSpeed: 12, maxRides: 3, maxLts: 2, carspeedScale: null,
};
const { carspeedScale, ...GENERAL } = ROUTED;
const DRAWN = { ...GENERAL, drawsPerMinute: 5, seed: 7 };

async function cases() {
  const network = await sampleNetwork();
  const named = await peabiru.buildNetwork({ pbf: read("spo_osm.pbf"), streetNames: true });
  const pts = rows(samplePoints(), 0, 3);
  const od = [network, pts, pts];
  const walk = { mode: "WALK", departureDatetime: DEPARTURE, maxTripDuration: 30, ...quiet };
  const transit = { ...walk, mode: ["WALK", "TRANSIT"] };
  const places = { demandColname: "population", cutoff: 10, ...quiet };
  const fareStructure = await peabiru.setupFareStructure(network, 4);
  const demand = { from_id: [pts.id[0]], to_id: [pts.id[1]], trips: [1] };
  const files = { pbf: read("spo_osm.pbf") };
  return {
    done: () => named.free(),
    list: [
      ["travelTimeMatrix", od, walk, { ...DRAWN, maxFare: Infinity }],
      ["expandedTravelTimeMatrix", od, transit, { ...DRAWN, breakdown: false }],
      ["arrivalTravelTimeMatrix", od, { mode: transit.mode, arrivalDatetime: DEPARTURE, ...quiet }, { arrivalDatetime: DEPARTURE, drawsPerMinute: 5, breakdown: false }],
      ["accessibility", od, { ...walk, opportunitiesColnames: "jobs", cutoffs: 20 }, { ...DRAWN, decayFunction: "step", decayValue: 10 }],
      ["paretoFrontier", od, { ...transit, fareStructure, fareCutoffs: [0, 4] }, { ...GENERAL, seed: 7 }],
      ["isochrone", [network, pts], { mode: "WALK", departureDatetime: DEPARTURE, cutoffs: 20, ...quiet },
        { modeEgress: "WALK", departureDatetime: DEPARTURE, timeWindow: 5, polygonOutput: false, zoom: 10, maxWalkTime: 10, walkSpeed: 3.6, nThreads: 1 }],
      ["detailedItineraries", od, walk,
        { ...GENERAL, suboptimalMinutes: 0, allToAll: false, shortestPath: false, dropGeometry: false, osmLinkIds: false, rideDetails: false, maxFare: Infinity }],
      ["tripOptions", od, transit,
        { ...GENERAL, maxOptions: 3, walkResolution: 1, allToAll: false, itineraries: false, byDeparture: false, dropGeometry: false, osmLinkIds: false, rideDetails: false, maxFare: Infinity }],
      ["assignDemand", [network, demand, pts, pts], transit, { ...GENERAL, method: "shortest", waitFactor: 0.5, byTrip: false, capacityLimit: false }],
      ["drivingDirections", [named, pts, pts], quiet,
        { ...STREET, maxWalkTime: undefined, maxCarTime: 30, allToAll: false, dropGeometry: false, format: "table", geometry: "polyline", drivingSide: "right" }],
      ["matchTrace", [network, { lon: pts.lon, lat: pts.lat }], quiet,
        { mode: "CAR", output: "points", radius: 50, gpsAccuracy: 5, dropGeometry: false, nThreads: 1, verbose: false, progress: false }],
      ["locateFacilities", od, { ...places, nFacilities: 1 },
        { nFacilities: 1, model: "max_coverage", demandColname: "population", cutoff: 10, swap: false, minGain: 0, coverage: 1, percentile: 50, maxTripDuration: 30, nThreads: 1, unreachableTime: 60 }],
      ["floatingCatchment", od, { ...places, supplyColname: "jobs" },
        { demandColname: "population", supplyColname: "jobs", cutoff: 10, decayFunction: "binary", percentile: 50, maxTripDuration: 30 }],
      ["allocateBudget", [{ group: ["a"], marginal: [3] }], { budget: 1 }, { budget: 1, criterion: "sum" }],
      ["distanceMatrix", [pts, pts], { maxDistance: 1000 }, { maxDistance: 1000 }],
      ["findSnap", [network, pts], {}, { mode: "WALK", radius: 1600 }],
      ["transitSupply", [network], { date: "2019-05-13", ...quiet }, { date: "2019-05-13", layover: 60 }],
      ["transitVehicles", [network], { date: "2019-05-13", ...quiet }, { date: "2019-05-13", layover: 60, resolution: 300, terminalRadius: 0 }],
      ["transitPatterns", [network], {}, { stopTimes: false }],
      ["checkTransitAvailability", [network], { startDate: "2019-05-13", endDate: "2019-05-14" }, { startDate: "2019-05-13", endDate: "2019-05-14" }],
      ["buildNetwork", [files], {}, {}],
    ],
  };
}

test("options of one value refuse it inside an array", async () => {
  const { list, done } = await cases();
  let tried = 0;
  const missed = [];
  for (const [name, args, given, single] of list) {
    await peabiru[name](...args, given); // the call is good without them
    for (const [key, value] of Object.entries(single)) {
      if (value === undefined) continue;
      const held = [[value]];
      if (typeof value === "number") held.push(Float64Array.of(value));
      for (const x of held) {
        let message = null;
        try {
          await peabiru[name](...args, { ...given, [key]: x });
        } catch (e) {
          message = `${e.name}: ${e.message}`;
        }
        if (message === null || !/^(TypeError|RangeError)/.test(message) || !new RegExp(`['\`]${key}['\`]`).test(message)) missed.push(`${name} ${key} ${x.constructor.name}: ${message}`);
        tried++;
      }
    }
  }
  done();
  assert.deepEqual(missed, []);
  assert.ok(tried > 200);
});

test("what buildNetwork(), toBytes() and setupFareStructure() take one of is refused in an array", async () => {
  const single = (key) => (e) => e instanceof TypeError && e.message.includes(`'${key}' failed: Must be a single value`);
  for (const key of ["streetNames", "carHierarchy", "carOnly", "roadFeatures", "useWorkers"]) {
    await assert.rejects(() => peabiru.buildNetwork({ pbf: read("spo_osm.pbf"), [key]: [false] }), single(key));
  }
  const network = await sampleNetwork();
  await assert.rejects(() => network.toBytes({ mappable: [false] }), single("mappable"));
  await assert.rejects(() => peabiru.setupFareStructure(network, [4]), single("baseFare"));
  await assert.rejects(() => peabiru.setupFareStructure(network, 4, { by: ["MODE"] }), single("by"));
});

test("options of several values take one in an array", async () => {
  const network = await sampleNetwork();
  const pts = rows(samplePoints(), 0, 2);
  const a = await peabiru.travelTimeMatrix(network, pts, pts, { mode: ["WALK"], percentiles: [50], ...quiet });
  assert.deepEqual(a, await peabiru.travelTimeMatrix(network, pts, pts, { mode: "WALK", ...quiet }));
});
