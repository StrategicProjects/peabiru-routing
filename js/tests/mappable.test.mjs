// toBytes({ mappable: true }), the bytes loadNetwork() uses where they are,
// and verifyNetwork(). That every function gives the same on them is tested
// in the core; these check it in WebAssembly and the JavaScript layer,
// inline and on workers.

import assert from "node:assert/strict";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, sampleNetwork, samplePoints } from "./helpers.mjs";

const input = () => ({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }], streetNames: true, carHierarchy: true });
const pts = samplePoints();
const few = { id: pts.id.slice(0, 8), lon: pts.lon.slice(0, 8), lat: pts.lat.slice(0, 8) };

let saved;
/** A network, and its bytes read whole and used where they are. */
const files = async () => {
  if (!saved) {
    const net = await peabiru.buildNetwork(input());
    saved = { net, whole: await net.toBytes(), mappable: await net.toBytes({ mappable: true }) };
  }
  return saved;
};

/** What a network gives: directions, itineraries, matrices and a match. */
async function tables(net) {
  const out = {
    directions: await peabiru.drivingDirections(net, few, few, { allToAll: true, dropGeometry: true }),
    osrm: await peabiru.drivingDirections(net, few, few, { format: "osrm" }),
    car: await peabiru.detailedItineraries(net, few, few, { allToAll: true, mode: "CAR", departureDatetime: DEPARTURE }),
    match: await peabiru.matchTrace(net, few, { radius: 1000, dropGeometry: true }),
    snap: await peabiru.findSnap(net, pts),
    transit: await peabiru.travelTimeMatrix(net, pts, pts, { mode: ["WALK", "TRANSIT"], departureDatetime: DEPARTURE, timeWindow: 5, drawsPerMinute: 1, seed: 7 }),
    info: net.info(),
    warnings: net.buildWarnings(),
  };
  for (const mode of ["WALK", "BICYCLE", "CAR"]) out[mode] = await peabiru.travelTimeMatrix(net, pts, pts, { mode });
  return out;
}

test("a network used from its bytes gives the same tables", async () => {
  const { net, whole, mappable } = await files();
  assert.deepEqual([whole[8], mappable[8]], [3, 4]);
  assert.deepEqual(await net.toBytes({ mappable: false }), whole);
  const want = await tables(net);
  assert.ok(want.directions.length > 0 && want.match.length > 0);
  assert.ok(want.info.street_names && want.info.car_hierarchy);
  const given = mappable.slice();
  for (const options of [undefined, { nThreads: 2 }]) {
    const loaded = await peabiru.loadNetwork(given, options);
    assert.deepEqual(await tables(loaded), want);
    // saved again, either way, the same bytes
    assert.deepEqual(await loaded.toBytes(), whole);
    assert.deepEqual(await loaded.toBytes({ mappable: true }), mappable);
    // a scenario outlives the network it was made from
    const more = await peabiru.applyTransitScenario(loaded, [{ type: "add_stops", stops: [{ stopId: "new", lon: -46.6335, lat: -23.5505 }] }]);
    const walk = await peabiru.travelTimeMatrix(more, pts, pts, { mode: "WALK" });
    loaded.free();
    assert.deepEqual(await peabiru.travelTimeMatrix(more, pts, pts, { mode: "WALK" }), walk);
    more.free();
  }
  // the caller's bytes are neither taken nor written to
  assert.deepEqual(given, mappable);
});

test("a worker stopped by an aborted call starts again from the kept bytes", async () => {
  const { net, mappable } = await files();
  const pool = await peabiru.loadNetwork(mappable, { nThreads: 2 });
  const stop = new AbortController();
  const call = peabiru.travelTimeMatrix(pool, pts, pts, { mode: "CAR", signal: stop.signal });
  stop.abort();
  await assert.rejects(call, { name: "AbortError" });
  assert.deepEqual(await peabiru.travelTimeMatrix(pool, pts, pts, { mode: "CAR" }), await peabiru.travelTimeMatrix(net, pts, pts, { mode: "CAR" }));
  pool.free();
});

test("verifyNetwork finds what is wrong with saved bytes", async () => {
  const { whole, mappable } = await files();
  const plain = await (await sampleNetwork()).toBytes();
  for (const bytes of [plain, whole, mappable]) assert.equal(await peabiru.verifyNetwork(bytes), undefined);
  assert.equal(await peabiru.verifyNetwork(mappable.slice().buffer), undefined);
  for (const bytes of [whole, mappable]) {
    for (const at of [200, Math.floor(bytes.length / 3), bytes.length - 100]) {
      const flipped = bytes.slice();
      flipped[at] ^= 0x10;
      await assert.rejects(() => peabiru.verifyNetwork(flipped), /the saved network is (damaged|not consistent)/);
    }
    const half = bytes.subarray(0, bytes.length >> 1);
    await assert.rejects(() => peabiru.verifyNetwork(half), /the saved network is incomplete/);
    await assert.rejects(() => peabiru.loadNetwork(half), /the saved network is incomplete/);
  }
  // what loadNetwork() does not look at: a latitude
  const flipped = mappable.slice();
  flipped[200] ^= 0x01;
  (await peabiru.loadNetwork(flipped)).free();
  await assert.rejects(() => peabiru.verifyNetwork(flipped), /damaged/);
  await assert.rejects(() => peabiru.verifyNetwork(read("spo_gtfs.zip")), /not a saved peabiru network/);
  await assert.rejects(() => peabiru.verifyNetwork("city.network"), TypeError);
  await assert.rejects(() => peabiru.verifyNetwork(), TypeError);
});

test("toBytes checks mappable", async () => {
  const { net } = await files();
  for (const mappable of [null, "yes", [true, false]]) {
    await assert.rejects(() => net.toBytes({ mappable }), /mappable/);
  }
});
