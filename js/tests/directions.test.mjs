// drivingDirections(). The maneuvers are the core's, tested there; these
// check the JavaScript layer, inline and on workers, and that the tables are
// those of the command line: the files spo_directions.csv and
// spo_directions.jsonl are what it writes for the four pairs below (the test
// directions_the_packages_compare_with of crates/peabiru-cli keeps them so,
// here and in the other packages).

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, sampleNetwork, samplePoints } from "./helpers.mjs";

const COLUMNS = ["from_id", "to_id", "step", "type", "modifier", "exit", "name", "ref", "destination", "destination_ref",
  "junction_ref", "distance", "duration", "bearing_before", "bearing_after", "lon", "lat"];
const NUMBERS = new Set(["step", "exit", "distance", "duration", "bearing_before", "bearing_after", "lon", "lat"]);
const input = () => ({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }], streetNames: true });
const pts = samplePoints();
const pick = (rows) => rows.map((i) => ({ id: pts.id[i], lon: pts.lon[i], lat: pts.lat[i] }));
// the last destination is far from any street
const from = pick([21, 13, 0, 0]);
const to = [...pick([15, 4, 20]), { id: "far", lon: -46.9, lat: -23.9 }];
const file = (name) => readFileSync(new URL(`data/${name}`, import.meta.url), "utf8").trim().split(/\r?\n/);

let network;
const namedNetwork = async () => (network ??= await peabiru.buildNetwork(input()));
const way = async (options = {}, net) =>
  peabiru.drivingDirections(net ?? await namedNetwork(), from, to, { departureDatetime: DEPARTURE, ...options });

/** The rows of the command line's table, as features. */
function written() {
  const [header, ...lines] = file("spo_directions.csv");
  assert.equal(header, [...COLUMNS, "geometry"].join(","));
  return lines.map((line) => {
    // the line is the only quoted field, and the last
    const at = line.indexOf('"LINESTRING (');
    const cells = line.slice(0, at - 1).split(",");
    const properties = Object.fromEntries(COLUMNS.map((c, k) => [c, cells[k] === "" ? null : NUMBERS.has(c) ? Number(cells[k]) : cells[k]]));
    const coordinates = line.slice(at + 13, -2).split(", ").map((p) => p.split(" ").map(Number));
    return { type: "Feature", properties, geometry: { type: "LineString", coordinates } };
  });
}

test("the maneuvers are those of the command line", async () => {
  const x = await way();
  assert.equal(x.type, "FeatureCollection");
  assert.deepEqual(Object.keys(x.features[0].properties), COLUMNS);
  assert.deepEqual(x.features, written());
  // the pair without a trip has no rows
  assert.ok(x.features.every((f) => f.properties.to_id !== "far"));
  const rows = await way({ dropGeometry: true, departureDatetime: null });
  assert.deepEqual(rows, x.features.map((f) => f.properties));
  assert.deepEqual(await way({ maxTripDuration: 1 }), { type: "FeatureCollection", features: [] });
  assert.deepEqual(await way({ maxTripDuration: 1, dropGeometry: true }), []);
});

test("format osrm gives the answers of the command line, parsed", async () => {
  const x = await way({ format: "osrm" });
  assert.equal(x.length, 4);
  assert.deepEqual(Object.keys(x[0]), ["from_id", "to_id", "osrm"]);
  // the same text, once written again
  assert.deepEqual(x.map((r) => JSON.stringify(r)), file("spo_directions.jsonl"));
  assert.deepEqual(x[3].osrm, { code: "NoRoute", message: "No route found between points" });
  // the defaults, given
  assert.deepEqual(await way({ format: "osrm", geometry: "polyline6", drivingSide: "right" }), x);
  const [left] = await way({ format: "osrm", geometry: "geojson", drivingSide: "left" });
  const table = (await way()).features.filter((f) => f.properties.to_id === to[0].id);
  const { steps } = left.osrm.routes[0].legs[0];
  assert.ok(steps.every((s) => s.driving_side === "left"));
  assert.deepEqual(steps.map((s) => s.geometry), table.map((f) => f.geometry));
  assert.deepEqual(steps.map((s) => s.maneuver.type), table.map((f) => f.properties.type));
  assert.notDeepEqual(await way({ format: "osrm", geometry: "polyline" }), x);
});

test("workers give the same directions, and can be stopped", async () => {
  const net = await namedNetwork();
  const pool = await peabiru.buildNetwork({ ...input(), nThreads: 3 });
  try {
    for (const options of [{}, { dropGeometry: true }, { format: "osrm" }]) {
      assert.deepEqual(await way(options, pool), await way(options));
      const all = { ...options, allToAll: true };
      assert.deepEqual(await peabiru.drivingDirections(pool, pts, pts, all), await peabiru.drivingDirections(net, pts, pts, all));
    }
    const stop = new AbortController();
    const call = peabiru.drivingDirections(pool, pts, pts, { allToAll: true, signal: stop.signal });
    stop.abort();
    await assert.rejects(call, { name: "AbortError" });
    assert.deepEqual(await way({}, pool), await way());
  } finally {
    pool.free();
  }
});

test("with the way to the streets the durations are those of the car itineraries with the same ends", async () => {
  const net = await namedNetwork();
  const options = { allToAll: true, dropGeometry: true, walkSpeed: 5 };
  const rows = await peabiru.drivingDirections(net, pts, pts, options);
  const trips = await peabiru.detailedItineraries(net, pts, pts, { ...options, mode: "CAR" });
  const drives = new Map();
  for (const r of rows) {
    const pair = `${r.from_id} ${r.to_id}`;
    const drive = drives.get(pair) ?? { seconds: 0, first: r };
    drives.set(pair, { ...drive, seconds: drive.seconds + r.duration, last: r });
  }
  assert.deepEqual([...drives.keys()], trips.map((t) => `${t.from_id} ${t.to_id}`));
  // an itinerary starts and ends where findSnap() says, on streets with two
  // ways, and the directions on one-way streets too when these are nearer
  const snap = await peabiru.findSnap(net, pts, { mode: "CAR" });
  const usual = (id, r) => {
    const i = snap.point_id.indexOf(id);
    return Math.abs(r.lon - snap.snap_lon[i]) < 2e-7 && Math.abs(r.lat - snap.snap_lat[i]) < 2e-7;
  };
  // the seconds are those driven; an itinerary has those on foot between the
  // points and the streets too, whole at each end
  const walk = (id) => Math.floor(snap.distance[snap.point_id.indexOf(id)] / (5 / 3.6));
  let same = 0;
  let most = 0;
  let longest = 0;
  for (const t of trips) {
    const { seconds, first, last } = drives.get(`${t.from_id} ${t.to_id}`);
    const walked = walk(t.from_id) + walk(t.to_id);
    const off = Math.abs((seconds + walked) / 60 - t.total_duration);
    if (usual(t.from_id, first) && usual(t.to_id, last)) {
      same += 1;
      longest = Math.max(longest, walked);
      assert.ok(off <= 0.0501);
    } else {
      most = Math.max(most, off);
    }
  }
  assert.equal(same, 25);
  assert.equal(longest, 66);
  assert.ok(most > 1);
});

test("the limits are of the time driven, whatever the walk to the streets", async () => {
  const net = await namedNetwork();
  const all = { allToAll: true, dropGeometry: true };
  const byPair = (rows) => {
    const pairs = new Map();
    for (const r of rows) {
      const pair = `${r.from_id} ${r.to_id}`;
      pairs.set(pair, [...(pairs.get(pair) ?? []), r]);
    }
    return pairs;
  };
  const driven = (rows) => rows.reduce((s, r) => s + r.duration, 0);
  const x = byPair(await peabiru.drivingDirections(net, pts, pts, all));
  const rows = await peabiru.drivingDirections(net, pts, pts, { ...all, maxTripDuration: 6 });
  const short = byPair(rows);
  const place = (rows) => `${rows.at(-1).lon} ${rows.at(-1).lat}`;
  for (const [pair, rows] of x) {
    if (driven(rows) <= 360) {
      assert.deepEqual(short.get(pair), rows);
    } else if (short.has(pair)) {
      // to another street than the one-way street of the destination, which
      // it does not reach in time
      assert.ok(driven(short.get(pair)) <= 360);
      assert.notEqual(place(short.get(pair)), place(rows));
    }
  }
  const slow = { ...all, maxCarTime: 6, walkSpeed: 0.5 };
  assert.deepEqual(await peabiru.drivingDirections(net, pts, pts, slow), rows);
  // the itinerary of as long a limit has that walk in it
  const trips = byPair(await peabiru.detailedItineraries(net, pts, pts, { ...all, mode: "CAR", maxTripDuration: 6, walkSpeed: 0.5 }));
  assert.ok([...short.keys()].filter((pair) => !trips.has(pair)).length > 50);
});

test("limits, scenarios and a single point", async () => {
  const total = (rows) => rows.reduce((s, r) => s + r.duration, 0);
  const pairs = (rows) => new Set(rows.map((r) => r.to_id)).size;
  const rows = await way({ dropGeometry: true });
  assert.ok(total(await way({ dropGeometry: true, carspeedScale: 0.5 })) > total(rows));
  assert.ok(pairs(await way({ dropGeometry: true, maxCarTime: 7 })) < pairs(rows));
  const warnings = [];
  const one = await peabiru.drivingDirections(await namedNetwork(), pick([0]), pick([4, 20]), {
    dropGeometry: true, onWarning: (m) => warnings.push(m),
  });
  assert.equal(pairs(one), 2);
  assert.deepEqual(warnings, ["'origins' was expanded to match the number of destinations."]);
});

test("a network without street names is an error", async () => {
  const plain = await sampleNetwork();
  await assert.rejects(() => way({}, plain), { name: "RangeError", message: /built without them.*streetNames: true/ });
});

test("the options are checked", async () => {
  for (const [options, message] of [
    [{ format: "csv" }, /'format' must be "table" or "osrm", not "csv"/],
    [{ format: null }, /'format' failed: Must be of type 'string'/],
    [{ format: "osrm", geometry: "wkt" }, /'geometry' must be "polyline6", "polyline" or "geojson", not "wkt"/],
    [{ format: "osrm", drivingSide: "both" }, /'drivingSide' must be "right" or "left", not "both"/],
    [{ geometry: "polyline" }, /'geometry' is an option of format "osrm"/],
    [{ drivingSide: "right" }, /'drivingSide' is an option of format "osrm"/],
    [{ format: "osrm", dropGeometry: true }, /needs the lines/],
    [{ dropGeometry: null }, /'dropGeometry'/],
    [{ walkSpeed: 0 }, /'walkSpeed'/],
    [{ maxCarTime: 0 }, /'maxCarTime'/],
    [{ maxTripDuration: 1.5 }, /'maxTripDuration'/],
    [{ carspeedScale: -1 }, /'carspeedScale'/],
    [{ nThreads: 0 }, /'nThreads'/],
    [{ departureDatetime: "now" }, /departureDatetime/],
    [{ mode: "CAR" }, /unknown option 'mode'/],
  ]) await assert.rejects(() => way(options), { message });
});
