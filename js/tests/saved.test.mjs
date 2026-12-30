// A network saved as bytes (network.toBytes()) and read back
// (loadNetwork()) is the network that was saved, inline and on workers,
// and bytes that are not a saved network are refused.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, sampleNetwork, samplePoints } from "./helpers.mjs";

const pts = samplePoints();
const transit = {
  mode: ["WALK", "TRANSIT"],
  departureDatetime: DEPARTURE,
  timeWindow: 20,
  percentiles: [25, 50, 75],
  drawsPerMinute: 2,
  seed: 7,
};

/** Results of a network to compare with another's. */
async function probe(net) {
  const out = {};
  for (const mode of ["WALK", "BICYCLE", "CAR"]) out[mode] = await peabiru.travelTimeMatrix(net, pts, pts, { mode });
  out.transit = await peabiru.travelTimeMatrix(net, pts, pts, transit);
  out.expanded = await peabiru.expandedTravelTimeMatrix(net, pts, pts, { mode: transit.mode, departureDatetime: DEPARTURE, timeWindow: 3, drawsPerMinute: 1, seed: 7, breakdown: true });
  out.snap = await peabiru.findSnap(net, pts);
  out.iso = await peabiru.isochrone(net, { id: ["a"], lon: [pts.lon[0]], lat: [pts.lat[0]] }, { mode: "WALK", cutoffs: [10, 20] });
  out.info = net.info();
  out.warnings = net.buildWarnings();
  return out;
}

test("a network read from its bytes is the network that was saved", async () => {
  const net = await sampleNetwork();
  const bytes = await net.toBytes();
  assert.ok(bytes instanceof Uint8Array && bytes.length > 100_000);
  // the same bytes each time
  assert.deepEqual(await net.toBytes(), bytes);
  const expected = await probe(net);

  const loaded = await peabiru.loadNetwork(bytes);
  assert.equal(loaded.workers, 0);
  assert.deepEqual(await probe(loaded), expected);
  // and saved again, the same bytes
  assert.deepEqual(await loaded.toBytes(), bytes);
  loaded.free();
  await assert.rejects(() => loaded.toBytes(), /was freed/);

  // an ArrayBuffer, and a view of part of one
  const padded = new Uint8Array(bytes.length + 16);
  padded.set(bytes, 8);
  for (const given of [bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength), new DataView(padded.buffer, 8, bytes.length)]) {
    const again = await peabiru.loadNetwork(given, { nThreads: 1 });
    assert.deepEqual(again.info(), expected.info);
    again.free();
  }
});

test("a saved network is read by the workers of a pool, and saved from one", async () => {
  const net = await sampleNetwork();
  const bytes = await net.toBytes();
  const expected = await probe(net);
  const pool = await peabiru.loadNetwork(bytes, { nThreads: 3 });
  assert.equal(pool.workers, 3);
  assert.deepEqual(await probe(pool), expected);
  assert.deepEqual(await pool.toBytes(), bytes);
  // a worker stopped by an aborted call starts again from the kept bytes
  const stop = new AbortController();
  const call = peabiru.travelTimeMatrix(pool, pts, pts, { mode: "CAR", signal: stop.signal });
  stop.abort();
  await assert.rejects(call, { name: "AbortError" });
  assert.deepEqual(await peabiru.travelTimeMatrix(pool, pts, pts, { mode: "CAR" }), expected.CAR);
  pool.free();

  // a network built on workers gives the same bytes
  const built = await peabiru.buildNetwork({
    pbf: read("spo_osm.pbf"),
    gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }],
    nThreads: 2,
  });
  assert.deepEqual(await built.toBytes(), bytes);
  built.free();
  const one = await peabiru.loadNetwork(bytes, { useWorkers: true });
  assert.equal(one.workers, 1);
  one.free();
});

test("the elevation model and its raster come back with the network", async () => {
  const input = { pbf: read("spo_osm.pbf"), tif: readFileSync(new URL("./data/spo_hills.tif", import.meta.url)), elevation: "MINETTI" };
  const net = await peabiru.buildNetwork(input);
  const loaded = await peabiru.loadNetwork(await net.toBytes());
  assert.equal(loaded.info().elevation, "MINETTI");
  // more origins than destinations: the rule that depends on the raster
  const few = { id: pts.id.slice(0, 5), lon: pts.lon.slice(0, 5), lat: pts.lat.slice(0, 5) };
  assert.deepEqual(await peabiru.travelTimeMatrix(loaded, pts, few, { mode: "WALK" }), await peabiru.travelTimeMatrix(net, pts, few, { mode: "WALK" }));
  net.free();
  loaded.free();
});

test("bytes that are not a saved network are refused", async () => {
  const bytes = await (await sampleNetwork()).toBytes();
  for (const options of [undefined, { nThreads: 2 }]) {
    await assert.rejects(() => peabiru.loadNetwork(bytes.subarray(0, bytes.length >> 1), options), /the saved network is incomplete/);
    const damaged = bytes.slice();
    damaged[Math.floor(bytes.length / 3)] ^= 0x10;
    await assert.rejects(() => peabiru.loadNetwork(damaged, options), /the saved network is damaged/);
    const newer = bytes.slice();
    newer[8] = 3;
    await assert.rejects(() => peabiru.loadNetwork(newer, options), /saved in format 3 by peabiru .* reads formats 1 and 2 only: build the network again/);
    await assert.rejects(() => peabiru.loadNetwork(read("spo_gtfs.zip"), options), /not a saved peabiru network/);
    await assert.rejects(() => peabiru.loadNetwork(new Uint8Array(0), options), /not a saved peabiru network/);
  }
});

test("loadNetwork() and toBytes() check their arguments", async () => {
  const net = await sampleNetwork();
  const bytes = await net.toBytes();
  await assert.rejects(() => peabiru.loadNetwork("city.network"), TypeError);
  await assert.rejects(() => peabiru.loadNetwork(), TypeError);
  await assert.rejects(() => peabiru.loadNetwork(bytes, { threads: 2 }), /unknown option 'threads'/);
  await assert.rejects(() => peabiru.loadNetwork(bytes, { pbf: bytes }), /unknown option 'pbf'/);
  await assert.rejects(() => peabiru.loadNetwork(bytes, { nThreads: 2, useWorkers: false }), /useWorkers/);
  await assert.rejects(() => peabiru.loadNetwork(bytes, { nThreads: 1.5 }), /nThreads/);
  await assert.rejects(() => peabiru.loadNetwork(bytes, { onWarning: "no" }), TypeError);
  await assert.rejects(() => net.toBytes({ nThreads: 2 }), /unknown option 'nThreads'/);
  const stopped = new AbortController();
  stopped.abort();
  await assert.rejects(() => net.toBytes({ signal: stopped.signal }), { name: "AbortError" });
});
