// buildNetwork({ roadFeatures, surfaceSpeeds }) and `avoid`. The ways are the
// core's, tested there; these check the JavaScript layer, and that the
// tables are those of the command line: the files river_*.csv and
// river_directions.jsonl are what it writes (the test
// road_features_the_packages_compare_with of crates/peabiru-cli keeps them
// so, here and in the other packages) for river_osm.pbf, which
// tools/river_sample.py makes.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, samplePoints } from "./helpers.mjs";

const data = (name) => readFileSync(new URL(`data/${name}`, import.meta.url));
const pbf = new Uint8Array(data("river_osm.pbf"));
const river = (options) => peabiru.buildNetwork({ pbf, roadFeatures: true, ...options });
/** The rows of a table of the command line, as objects of text. */
function written(name) {
  const [header, ...lines] = data(name).toString("utf8").replaceAll("\r", "").trim().split("\n");
  const names = header.split(",");
  return lines.map((line) => {
    const values = line.match(/("([^"]|"")*"|[^,]*)(,|$)/g).map((v) => v.replace(/,$/, "").replace(/^"|"$/g, ""));
    return Object.fromEntries(names.map((n, i) => [n, values[i]]));
  });
}
const text = (row) => Object.fromEntries(Object.entries(row).map(([k, v]) => [k, v === null ? "" : String(v)]));
const places = (() => {
  const rows = written("river_points.csv");
  return { id: rows.map((r) => r.id), lon: rows.map((r) => Number(r.lon)), lat: rows.map((r) => Number(r.lat)) };
})();
const place = (i) => ({ id: [places.id[i]], lon: [places.lon[i]], lat: [places.lat[i]] });
const ALL = ["toll", "ferry", "unpaved"];
const ROAD = ["toll_distance", "ferry_distance", "unpaved_distance", "not_avoided"];

let built;
const marked = async () => (built ??= await river({ streetNames: true }));
const steps = async (options, network) => peabiru.drivingDirections(network ?? (await marked()), places, places, { allToAll: true, dropGeometry: true, ...options });
const trips = async (options, network) => peabiru.detailedItineraries(network ?? (await marked()), places, places, { mode: "CAR", allToAll: true, dropGeometry: true, departureDatetime: DEPARTURE, ...options });

test("the directions are those of the command line", async () => {
  const x = await steps({ avoid: ALL });
  assert.deepEqual(Object.keys(x[0]).slice(-5), ["lat", ...ROAD]);
  const want = written("river_directions.csv").map(({ geometry, ...row }) => row);
  assert.deepEqual(x.map(text), want);
  const osrm = await steps({ avoid: "toll", format: "osrm", dropGeometry: false });
  const lines = data("river_directions.jsonl").toString("utf8").trim().split("\n");
  assert.deepEqual(osrm.map((r) => JSON.stringify(r)), lines.map((l) => JSON.stringify(JSON.parse(l))));
  // the order and repeats do not matter, and nothing is nothing
  assert.deepEqual(await steps({ avoid: ["unpaved", "toll", "ferry", "toll"] }), x);
  for (const avoid of [null, undefined, []]) assert.deepEqual(await steps({ avoid }), await steps());
  const lineRows = await steps({ avoid: ALL, dropGeometry: false });
  assert.deepEqual(lineRows.features.map((f) => f.properties), x);
  // in workers
  const pool = await river({ streetNames: true, nThreads: 2 });
  assert.deepEqual(pool.info(), (await marked()).info());
  assert.deepEqual(await steps({ avoid: ALL }, pool), x);
  assert.deepEqual(await trips({ avoid: ALL }, pool), await trips({ avoid: ALL }));
  pool.free();
});

test("the itineraries are those of the command line", async () => {
  const x = await trips({ avoid: ALL, maxCarTime: 13 });
  assert.deepEqual(Object.keys(x[0]).slice(-5), ["route", ...ROAD]);
  assert.deepEqual(x.map(text), written("river_itineraries.csv"));
  assert.deepEqual([...new Set(x.map((r) => r.not_avoided))].sort(), ["", "toll", "toll;ferry"]);
  const slower = await river({ surfaceSpeeds: { gravel: 0.5, roughPaved: 0.4 } });
  assert.deepEqual((await trips({}, slower)).map(text), written("river_itineraries_slower.csv"));
  slower.free();
  // in a pool, and with the names of the other packages
  const same = await river({ surfaceSpeeds: { rough_paved: 0.4, gravel: 0.5 }, nThreads: 2 });
  assert.deepEqual((await trips({}, same)).map(text), written("river_itineraries_slower.csv"));
  same.free();
  // the details of the rides come after
  const more = await peabiru.detailedItineraries(await marked(), place(0), place(1), { mode: "CAR", osmLinkIds: true, rideDetails: true });
  assert.deepEqual(Object.keys(more.features[0].properties).slice(15, 21), ["route", ...ROAD, "trip_id"]);
});

test("trips that are not by car have no such metres", async () => {
  const walks = await trips({ mode: "WALK" });
  assert.ok(walks.length > 0);
  for (const w of walks) assert.deepEqual(ROAD.map((k) => w[k]), [null, null, null, ""]);
});

test("a matched trace has the metres too", async () => {
  const over = [6.5, 8, 10, 12, 14, 16, 17.5].map((x) => ({ lon: -34 + x * 0.002, lat: -7.992 }));
  const x = await peabiru.matchTrace(await marked(), over, { output: "directions", dropGeometry: true });
  assert.deepEqual(Object.keys(x[0]).slice(-4), ROAD);
  assert.ok(x.reduce((sum, r) => sum + r.toll_distance, 0) > 2000);
  assert.ok(x.every((r) => r.not_avoided === ""));
});

test("streetEdges has the surface and the marks", async () => {
  const want = written("river_street_edges.csv");
  const ids = want.map((r) => Number(r.edge_id));
  const x = await peabiru.streetEdges(await marked(), ids);
  assert.deepEqual(Object.keys(x[0]).slice(-5), ["length_m", "surface", ...ALL]);
  assert.deepEqual(x.map(text), want);
  const of = (name) => {
    const { surface, toll, ferry, unpaved } = x.find((r) => r.name === name);
    return [surface, toll, ferry, unpaved];
  };
  assert.deepEqual(of("River Bridge"), ["paved", true, false, false]);
  assert.deepEqual(of("River Ferry"), [null, false, true, false]);
  // taken for unpaved, with nothing said of its surface
  assert.deepEqual(of("Farm Lane"), [null, false, false, true]);
  const pool = await river({ streetNames: true, nThreads: 2 });
  assert.deepEqual(await peabiru.streetEdges(pool, ids), x);
  pool.free();
  // the columns do not need the names
  const unnamed = await river();
  const warned = [];
  const y = await peabiru.streetEdges(unnamed, ids, { onWarning: (m) => warned.push(m) });
  assert.equal(warned.length, 1);
  assert.deepEqual(y.map((r) => [r.surface, r.toll, r.ferry, r.unpaved]), x.map((r) => [r.surface, r.toll, r.ferry, r.unpaved]));
  unnamed.free();
  // on a network without road features they are not there
  const plain = await peabiru.buildNetwork({ pbf, streetNames: true });
  const without = await peabiru.streetEdges(plain, [0, 14, 28, 392, 394]);
  const cut = (await peabiru.streetEdges(await marked(), [0, 14, 28, 392, 394])).map(({ surface, toll, ferry, unpaved, ...row }) => row);
  assert.deepEqual(without, cut);
  assert.equal(Object.keys(without[0]).at(-1), "length_m");
  plain.free();
});

test("a network without them gives the rows it gave", async () => {
  const plain = await peabiru.buildNetwork({ pbf, streetNames: true });
  assert.equal(plain.info().road_features, false);
  for (const rows of [await steps({}, plain), await trips({}, plain)]) {
    assert.ok(rows.every((r) => ROAD.every((k) => !(k in r))));
  }
  assert.ok(!JSON.stringify(await steps({ format: "osrm", dropGeometry: false }, plain)).includes("classes"));
  for (const call of [steps, trips]) {
    await assert.rejects(() => call({ avoid: "toll" }, plain), /buildNetwork\(\{ \.\.\., roadFeatures: true \}\)/);
    await call({ avoid: [] }, plain);
  }
  plain.free();
});

test("avoid is checked", async () => {
  for (const call of [steps, trips]) {
    await assert.rejects(() => call({ avoid: ["toll", "sand"] }), /'avoid' must be "toll", "ferry" or "unpaved", not "sand"/);
    for (const avoid of [true, 3, [null], ["toll", undefined]]) await assert.rejects(() => call({ avoid }), /avoid/);
  }
  for (const mode of ["WALK", "BICYCLE"]) await assert.rejects(() => trips({ mode, avoid: "toll" }), /mode "CAR" alone/);
  const spo = await peabiru.buildNetwork({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }] });
  const pts = samplePoints();
  const one = { id: [pts.id[0]], lon: [pts.lon[0]], lat: [pts.lat[0]] };
  await assert.rejects(() => peabiru.detailedItineraries(spo, one, one, { mode: ["CAR", "TRANSIT"], departureDatetime: DEPARTURE, avoid: "toll" }), /mode "CAR" alone/);
  spo.free();
});

test("surfaceSpeeds and roadFeatures are checked", async () => {
  for (const [surfaceSpeeds, message] of [
    [null, /Must be true, false or an object/],
    ["yes", /Must be true, false or an object/],
    [0.5, /Must be true, false or an object/],
    [{}, /Must be true, false or an object/],
    [{ stone: 0.5 }, /no value named "stone": the names are paved, roughPaved/],
    [{ gravel: 5 }, /gravel must be a factor above 0 and up to 1, not 5/],
    [{ gravel: NaN }, /gravel must be a factor/],
    [{ gravel: "much" }, /gravel must be a factor/],
    [{ earth: 0 }, /earth must be a factor/],
    [{ gravel: 0.5, bad: true }, /bad must be a speed above 0/],
    [{ veryBad: 0 }, /veryBad must be a speed above 0/],
    [{ veryBad: 3, very_bad: 4 }, /"veryBad" more than once/],
  ]) {
    await assert.rejects(() => river({ surfaceSpeeds }), message);
  }
  for (const roadFeatures of [null, "yes"]) await assert.rejects(() => river({ roadFeatures }), /roadFeatures/);
  const seconds = async (surfaceSpeeds) => {
    const net = await river({ surfaceSpeeds });
    const sum = (await trips({}, net)).reduce((s, r) => s + r.total_duration, 0);
    net.free();
    return sum;
  };
  assert.equal(await seconds({ gravel: 0.5, bad: Infinity }), await seconds({ gravel: 0.5 }));
  assert.ok((await seconds(true)) > (await seconds(false)));
  assert.ok((await seconds({ paved: 0.5 })) > (await seconds(true)));
});

test("a network keeps them in its bytes, with the car hierarchy too", async () => {
  const hierarchy = await river({ streetNames: true, carHierarchy: true });
  assert.equal(hierarchy.info().road_features, true);
  const want = (await trips({ avoid: ALL })).map((r) => r.total_duration);
  for (const mappable of [false, true]) {
    const bytes = await hierarchy.toBytes({ mappable });
    await peabiru.verifyNetwork(bytes);
    const loaded = await peabiru.loadNetwork(bytes);
    assert.deepEqual(loaded.info(), hierarchy.info());
    assert.deepEqual((await trips({ avoid: ALL }, loaded)).map((r) => r.total_duration), want);
    loaded.free();
  }
  hierarchy.free();
});
