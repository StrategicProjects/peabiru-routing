// buildNetwork({ carHierarchy: true }). That the trips by the hierarchy take
// the seconds of the search is tested in the core on thousands of networks;
// these check it in WebAssembly and the JavaScript layer, inline and on
// workers.

import assert from "node:assert/strict";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, samplePoints } from "./helpers.mjs";

const input = () => ({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }], streetNames: true });
const pts = samplePoints();

let named;
let prepared;
const networks = async () => {
  named ??= await peabiru.buildNetwork(input());
  prepared ??= await peabiru.buildNetwork({ ...input(), carHierarchy: true });
  return [named, prepared];
};

const directions = (net, options) => peabiru.drivingDirections(net, pts, pts, { allToAll: true, dropGeometry: true, ...options });
const seconds = (steps) => {
  const sums = {};
  for (const s of steps) sums[`${s.from_id} ${s.to_id}`] = (sums[`${s.from_id} ${s.to_id}`] ?? 0) + s.duration;
  return sums;
};

test("car trips take the same time by the hierarchy", async () => {
  const [plain, net] = await networks();
  const want = seconds(await directions(plain));
  assert.ok(Object.keys(want).length > 600);
  assert.deepEqual(seconds(await directions(net)), want);
  // the trips within a limit are the same ones
  const short = seconds(await directions(plain, { maxTripDuration: 5 }));
  assert.ok(Object.keys(short).length < Object.keys(want).length);
  assert.deepEqual(seconds(await directions(net, { maxTripDuration: 5 })), short);

  const trips = async (n) => {
    const x = await peabiru.detailedItineraries(n, pts, pts, { allToAll: true, mode: "CAR", departureDatetime: DEPARTURE });
    return x.features.map(({ properties: { distance, total_distance, ...rest } }) => rest);
  };
  assert.ok((await trips(plain)).length > 600);
  assert.deepEqual(await trips(net), await trips(plain));

  // a call that changes the speeds of cars searches, on both
  assert.deepEqual(await directions(net, { carspeedScale: 0.5 }), await directions(plain, { carspeedScale: 0.5 }));
  // and so do the matrices
  assert.deepEqual(await peabiru.travelTimeMatrix(net, pts, pts, { mode: "CAR" }), await peabiru.travelTimeMatrix(plain, pts, pts, { mode: "CAR" }));
});

test("the hierarchy is told by info(), saved with the network and kept by its workers", async () => {
  const [plain, net] = await networks();
  assert.equal(plain.info().car_hierarchy, false);
  assert.equal(net.info().car_hierarchy, true);
  const bytes = await net.toBytes();
  assert.equal(bytes[8], 3);
  const want = await directions(net);
  const loaded = await peabiru.loadNetwork(bytes);
  const pool = await peabiru.buildNetwork({ ...input(), carHierarchy: true, nThreads: 2 });
  for (const other of [loaded, pool]) {
    assert.deepEqual(other.info(), net.info());
    assert.deepEqual(await directions(other), want);
    assert.deepEqual(await other.toBytes(), bytes);
  }
  // a public transport scenario keeps it, unless it adds stops
  const fewer = await peabiru.applyTransitScenario(pool, [{ type: "scale_frequency", routeId: "CPTM L07", factor: 2 }]);
  assert.equal(fewer.info().car_hierarchy, true);
  const more = await peabiru.applyTransitScenario(net, [{ type: "add_stops", stops: [{ stopId: "new", lon: -46.6335, lat: -23.5505 }] }]);
  assert.equal(more.info().car_hierarchy, false);
  for (const other of [loaded, pool, fewer, more]) other.free();
});

test("buildNetwork checks carHierarchy", async () => {
  for (const carHierarchy of [null, "yes", [true, true]]) {
    await assert.rejects(() => peabiru.buildNetwork({ ...input(), carHierarchy }), /carHierarchy/);
  }
});
