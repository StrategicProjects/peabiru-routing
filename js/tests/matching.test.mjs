// matchTrace() and readTrace(). The matching is the core's, tested there;
// these check the JavaScript layer, inline and on workers, and that the
// tables are those of the command line: the files spo_match_*.csv and
// spo_match.jsonl are what it writes for the traces of spo_ride.gpx (the test
// matches_the_packages_compare_with of crates/peabiru-cli keeps them so, here
// and in the other packages).

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { read, sampleNetwork, samplePoints } from "./helpers.mjs";

const MANEUVER = ["step", "type", "modifier", "exit", "name", "ref", "destination", "destination_ref", "junction_ref",
  "distance", "duration", "bearing_before", "bearing_after", "lon", "lat"];
const COLUMNS = {
  route: ["trace_id", "stretch", "matched", "first_point", "last_point", "distance", "duration", "edge_ids"],
  points: ["trace_id", "point", "lon", "lat", "matched", "stretch", "edge_id", "osm_id", "offset", "distance", "matched_lon", "matched_lat"],
  directions: ["trace_id", "stretch", ...MANEUVER],
};
const TEXT = new Set(["trace_id", "edge_ids", "type", "modifier", "name", "ref", "destination", "destination_ref", "junction_ref"]);
const LOST = '1 trace(s) follow no street that a car may use: "far".';
const input = () => ({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }], streetNames: true });
const text = (name) => readFileSync(new URL(`data/${name}`, import.meta.url), "utf8");
const lines = (name) => text(name).trim().split(/\r?\n/);
const RIDE = { name: "spo_ride.gpx", data: readFileSync(new URL("data/spo_ride.gpx", import.meta.url)) };
// a line along two streets of the sample
const TWO = [{ lon: -46.62965, lat: -23.55601 }, { lon: -46.63306, lat: -23.55597 }];
const LINE = { type: "LineString", coordinates: TWO.map((p) => [p.lon, p.lat]) };

let network;
const namedNetwork = async () => (network ??= await peabiru.buildNetwork(input()));

/** matchTrace() of the file, whose last trace is far from any street. */
async function matched(options = {}, trace = RIDE, net) {
  const warnings = [];
  const x = await peabiru.matchTrace(net ?? await namedNetwork(), trace, { onWarning: (m) => warnings.push(m), ...options });
  assert.deepEqual(warnings, [LOST]);
  return x;
}

/** The rows of a table of the command line, and the lines of each. */
function written(table) {
  const [header, ...rows] = lines(`spo_match_${table}.csv`);
  const names = COLUMNS[table];
  assert.equal(header, [...names, ...(table === "points" ? [] : ["geometry"])].join(","));
  const cells = rows.map((r) => Array.from(r.matchAll(/(?:^|,)(?:"([^"]*)"|([^",]*))/g), (m) => m[1] ?? m[2]));
  const value = (c, v) => (v === "" ? null : TEXT.has(c) ? v : c === "matched" ? v === "true" : Number(v));
  return {
    rows: cells.map((r) => Object.fromEntries(names.map((c, k) => [c, value(c, r[k])]))),
    coordinates: table === "points" ? [] : cells.map((r) => r.at(-1).slice(12, -1).split(", ").map((p) => p.split(" ").map(Number))),
  };
}

test("the tables are those of the command line", async () => {
  for (const output of ["route", "directions"]) {
    const { rows, coordinates } = written(output);
    const x = await matched({ output });
    assert.equal(x.type, "FeatureCollection");
    assert.deepEqual(Object.keys(x.features[0].properties), COLUMNS[output]);
    assert.deepEqual(x.features, rows.map((properties, k) => ({ type: "Feature", properties, geometry: { type: "LineString", coordinates: coordinates[k] } })));
    assert.deepEqual(await matched({ output, dropGeometry: true }), rows);
  }
  const points = await matched({ output: "points" });
  assert.deepEqual(Object.keys(points[0]), COLUMNS.points);
  assert.deepEqual(points, written("points").rows);
  assert.deepEqual(await matched({ output: "points", dropGeometry: true }), points);
  // a gap, and the trace on no street
  const route = await matched({ dropGeometry: true });
  assert.deepEqual(route.filter((r) => r.trace_id === "2" || r.trace_id === "far").map((r) => r.matched), [true, false, true, false]);
  for (const r of route) assert.deepEqual([r.duration === null, r.edge_ids === "[]"], [!r.matched, !r.matched]);
});

test("format osrm gives the answers of the command line, parsed", async () => {
  const osrm = (options) => matched({ output: "directions", format: "osrm", ...options });
  const x = await osrm();
  assert.deepEqual(Object.keys(x[0]), ["trace_id", "osrm"]);
  // the same text, once written again
  assert.deepEqual(x.map((r) => JSON.stringify(r)), lines("spo_match.jsonl"));
  assert.deepEqual(x[3].osrm, { code: "NoMatch", message: "Could not match the trace." });
  assert.deepEqual(await osrm({ geometry: "polyline6", drivingSide: "right" }), x);
  const [left] = await osrm({ geometry: "geojson", drivingSide: "left" });
  const { steps } = left.osrm.matchings[0].legs[0];
  assert.ok(steps.every((s) => s.driving_side === "left" && s.geometry.type === "LineString"));
});

test("workers give the same, and can be stopped", async () => {
  const pool = await peabiru.buildNetwork({ ...input(), nThreads: 3 });
  try {
    for (const options of [{}, { output: "points" }, { output: "directions" }, { output: "directions", format: "osrm" }]) {
      assert.deepEqual(await matched(options, RIDE, pool), await matched(options));
      assert.deepEqual(await matched({ ...options, nThreads: 2 }, RIDE, pool), await matched(options));
    }
    const stop = new AbortController();
    const call = peabiru.matchTrace(pool, RIDE, { signal: stop.signal });
    stop.abort();
    await assert.rejects(call, { name: "AbortError" });
    // the error of a worker
    await assert.rejects(() => peabiru.matchTrace(pool, [...TWO, { lon: 1, lat: 95 }]), /point 3 of trace "1" is not a place in degrees/);
    assert.deepEqual(await matched({}, RIDE, pool), await matched());
  } finally {
    pool.free();
  }
});

test("readTrace gives the points that matchTrace takes", async () => {
  const x = peabiru.readTrace(RIDE.name, RIDE.data);
  assert.deepEqual(x, written("points").rows.map(({ trace_id, point, lon, lat }) => ({ trace_id, point, lon, lat })));
  assert.deepEqual(peabiru.readTrace("A.GPX", text("spo_ride.gpx")), x);
  const same = await matched();
  assert.deepEqual(await matched({}, x), same);
  const columns = Object.fromEntries(["trace_id", "lon", "lat"].map((c) => [c, x.map((r) => r[c])]));
  assert.deepEqual(await matched({}, { ...columns, lon: Float64Array.from(columns.lon) }), same);
  // the traces come in the order they first appear, whatever the rows between
  assert.deepEqual(await matched({}, [...x].sort((a, b) => a.point - b.point)), same);
  const kml = "<kml><Placemark><name>a</name><LineString><coordinates>1,2,0 3,4,0</coordinates></LineString></Placemark></kml>";
  assert.deepEqual(peabiru.readTrace("a.kml", kml), [{ trace_id: "a", point: 1, lon: 1, lat: 2 }, { trace_id: "a", point: 2, lon: 3, lat: 4 }]);
});

test("the line of a car itinerary gives its edges back", async () => {
  const net = await namedNetwork();
  const pts = samplePoints();
  const point = (i) => [{ id: pts.id[i], lon: pts.lon[i], lat: pts.lat[i] }];
  const trip = await peabiru.detailedItineraries(net, point(0), point(20), { mode: "CAR", osmLinkIds: true });
  const [feature] = trip.features;
  const many = { type: "MultiLineString", coordinates: [feature.geometry.coordinates] };
  for (const trace of [trip, feature, feature.geometry, many, { type: "GeometryCollection", geometries: [many] }]) {
    const [r] = await peabiru.matchTrace(net, trace, { gpsAccuracy: 5, dropGeometry: true });
    assert.equal(r.edge_ids, feature.properties.edge_id_list);
    assert.equal(r.trace_id, "1");
  }
});

test("lines have the ids of their features", async () => {
  const net = await sampleNetwork();
  const ids = async (features, onWarning = (m) => assert.fail(m)) => {
    const x = await peabiru.matchTrace(net, { type: "FeatureCollection", features }, { output: "points", onWarning });
    return [...new Set(x.map((r) => r.trace_id))];
  };
  const feature = (own, properties, geometry = LINE) => ({ type: "Feature", ...own, properties, geometry });
  // as in the test traces_that_are_on_no_street of the command line
  assert.deepEqual(await ids([
    feature({}, { name: "a", id: " ", trace_id: "b" }), feature({ id: "c" }, { name: "a" }), feature({ id: 8 }, { name: "a", id: 9 }),
    feature({}, { name: "a", id: null }), feature({}, { id: 1.5 }), feature({}, null),
  ]), ["b", "c", "9", "a", "1.5", "6"]);
  const warnings = [];
  const two = { type: "MultiLineString", coordinates: [LINE.coordinates, LINE.coordinates] };
  const point = { type: "Point", coordinates: [1, 2] };
  assert.deepEqual(await ids([feature({}, { id: "p" }, point), feature({}, { id: "a" }, two), feature({}, {}, null), feature({}, { id: "b" })],
    (m) => warnings.push(m)), ["a", "a/2", "b"]);
  assert.deepEqual(warnings, ["2 geometry(ies) of 'trace' other than lines are left out."]);
});

test("a GeoJSON file gives the same as its object", async () => {
  const net = await sampleNetwork();
  const point = { type: "Point", coordinates: [1, 2] };
  const features = [
    { type: "Feature", id: "caf\u00e9", properties: null, geometry: LINE }, { type: "Feature", properties: {}, geometry: point },
    { type: "Feature", properties: { id: 1.5 }, geometry: { type: "MultiLineString", coordinates: [LINE.coordinates, LINE.coordinates] } },
  ];
  const object = { type: "FeatureCollection", features };
  const text = `\ufeff${JSON.stringify(object)}`;
  const match = async (trace) => {
    const warnings = [];
    const x = await peabiru.matchTrace(net, trace, { output: "points", onWarning: (m) => warnings.push(m) });
    return [x, warnings];
  };
  const [want, [warning]] = await match(object);
  assert.deepEqual([...new Set(want.map((r) => r.trace_id))], ["caf\u00e9", "1.5", "1.5/2"]);
  assert.match(warning, /^1 geometry\(ies\) of 'trace' other than lines/);
  for (const data of [text, new TextEncoder().encode(text)]) {
    assert.deepEqual(await match({ name: "a.json", data }), [want, ["1 geometry(ies) of a.json other than lines are left out."]]);
  }
  const { warn } = console;
  const told = [];
  console.warn = (m) => told.push(m);
  try {
    const x = peabiru.readTrace("A.GEOJSON", text);
    assert.deepEqual([x.length, x[0]], [3 * LINE.coordinates.length, { trace_id: "caf\u00e9", point: 1, lon: LINE.coordinates[0][0], lat: LINE.coordinates[0][1] }]);
  } finally {
    console.warn = warn;
  }
  assert.deepEqual(told, ["1 geometry(ies) of A.GEOJSON other than lines are left out."]);
});

test("features of what is no collection are left alone", async () => {
  const net = await sampleNetwork();
  const features = [{ type: "LineString", coordinates: [[1, 2], [3, 4]] }];
  const match = (trace) => peabiru.matchTrace(net, trace, { dropGeometry: true });
  const want = await match(LINE);
  for (const odd of [{ ...LINE, features }, { ...LINE, features: [] }, { type: "Feature", geometry: LINE, features }]) {
    assert.deepEqual(await match(odd), want);
    assert.deepEqual(await match({ name: "a.json", data: JSON.stringify(odd) }), want);
  }
});

test("a GeoJSON file in another system is converted", async () => {
  // TWO in SIRGAS 2000 / UTM zone 23S, by PROJ 9.8.1
  const coordinates = [[333667.479043, 7393982.391736], [333319.317597, 7393982.859061]];
  const crs = { type: "name", properties: { name: "urn:ogc:def:crs:EPSG::31983" } };
  const x = peabiru.readTrace("utm.geojson", JSON.stringify({ type: "LineString", coordinates, crs }));
  assert.equal(x.length, 2);
  x.forEach((p, i) => assert.ok(Math.abs(p.lon - TWO[i].lon) < 1e-7 && Math.abs(p.lat - TWO[i].lat) < 1e-7));
});

test("radius, gpsAccuracy and the scenario are used", async () => {
  const net = await sampleNetwork();
  const match = (trace, options) => peabiru.matchTrace(net, trace, { dropGeometry: true, onWarning() {}, ...options });
  const [x] = await match(TWO);
  const [slow] = await match(TWO, { carspeedScale: 0.5 });
  assert.ok(slow.duration > x.duration);
  assert.equal(slow.edge_ids, x.edge_ids);
  const aside = TWO.map((p) => ({ ...p, lat: p.lat + 0.0002 }));
  assert.ok((await match(aside, { radius: 1, gpsAccuracy: 1 })).every((r) => !r.matched));
  assert.ok((await match(aside, { radius: 60, gpsAccuracy: 1 })).every((r) => r.matched));
  // a mode in any case, and ids that are numbers
  const [r] = await match(TWO.map((p) => ({ ...p, trace_id: 1e5 })), { mode: "car" });
  assert.equal(r.trace_id, "100000");
});

test("files and traces that are none are errors", async () => {
  const net = await namedNetwork();
  for (const [name, data, message] of [
    ["bad.gpx", "<gpx><trk></gpx>", /bad\.gpx: byte 11: <\/gpx> closes <trk>/],
    ["bad.kml", "<kml/>", /there are no lines/],
    ["bad.kmz", "PK", /unzip it/],
    ["ride.fit", "x", /ride\.fit/],
    ["a.geojson", "{", /a\.geojson: byte 2: not JSON/],
    ["b.json", "{}", /b\.json: byte 1: not GeoJSON: a geometry of no known type/],
    ["vrt.geojson", "<OGRVRTDataSource/>", /vrt\.geojson: byte 1: not JSON/],
    ["link.geojson", JSON.stringify({ ...LINE, crs: { type: "link", properties: { href: "http://127.0.0.1:9/crs" } } }), /the crs is a link, which is not followed/],
    ["nz.geojson", JSON.stringify({ ...LINE, crs: { type: "name", properties: { name: "EPSG:2193" } } }), /the crs is 'EPSG:2193', which is not supported: give the lines in one of/],
    ["a.csv", "lon,lat", /give matchTrace\(\) its points as rows/],
    [1, "x", /name' failed/],
    ["a.gpx", 1, /data' failed: Must be a Uint8Array/],
  ]) {
    assert.throws(() => peabiru.readTrace(name, data), message);
    await assert.rejects(() => peabiru.matchTrace(net, { name, data }), message);
  }
  const bad = (...coordinates) => ({ type: "LineString", coordinates });
  for (const [trace, message] of [
    [1, /'trace' failed: Must be points/], [null, /'trace' failed/], ["ride.gpx", /'trace' failed/], [{}, /'trace' failed/], [[1], /'trace' failed/],
    [[], /'trace' has no points/],
    [[TWO[0], { lon: 1 }], /A coordinate is missing in row 2 of 'trace'/],
    [[TWO[0], { lon: 1, lat: "2" }], /'trace\.lat' failed/],
    [{ lon: [1, 2] }, /'trace\.lat' failed/], [{ lat: [1, 2] }, /'trace\.lon' failed/],
    [{ lon: [1, 2], lat: [1] }, /same length/],
    [[{ ...TWO[0], trace_id: "a" }, TWO[1]], /The trace_id is missing in row 2/],
    [[TWO[0], { lon: 1, lat: 95 }], /point 2 of trace "1" is not a place in degrees/],
    [{ type: "Point", coordinates: [1, 2] }, /'trace' has no lines.*give points as rows/],
    [{ type: "FeatureCollection", features: [] }, /'trace' has no lines/],
    [{ type: "Topology" }, /"Topology" is no type of geometry/],
    [bad([1, 2], [3]), /bad coordinates/], [bad(["1", 2], [3, 4]), /bad coordinates/], [{ type: "MultiLineString" }, /bad coordinates/],
  ]) await assert.rejects(() => peabiru.matchTrace(net, trace), message);
});

test("the options are checked", async () => {
  const net = await namedNetwork();
  for (const [options, message] of [
    [{ mode: 1 }, /'mode'/],
    [{ radius: 0 }, /'radius'/],
    [{ radius: 1001 }, /'radius'/],
    [{ radius: null }, /'radius'/],
    [{ gpsAccuracy: -1 }, /'gpsAccuracy'/],
    [{ gpsAccuracy: 1e-200 }, /Element 1 is not >= 0\.01/],
    [{ gpsAccuracy: "10" }, /'gpsAccuracy'/],
    [{ output: "table" }, /'output' must be "route", "points" or "directions", not "table"/],
    [{ format: "csv" }, /'format' must be "table" or "osrm", not "csv"/],
    [{ format: "osrm" }, /it goes with output "directions", not "route"/],
    [{ format: "osrm", output: "points" }, /it goes with output "directions", not "points"/],
    [{ format: "osrm", output: "directions", dropGeometry: true }, /needs the lines/],
    [{ geometry: "polyline" }, /'geometry' is an option of format "osrm"/],
    [{ drivingSide: "left" }, /'drivingSide' is an option of format "osrm"/],
    [{ dropGeometry: null }, /'dropGeometry'/],
    [{ carspeedScale: -1 }, /'carspeedScale'/],
    [{ nThreads: 0 }, /'nThreads'/],
    [{ verbose: null }, /'verbose'/],
    [{ maxCarTime: 5 }, /unknown option 'maxCarTime'/],
  ]) await assert.rejects(() => peabiru.matchTrace(net, TWO, options), { message });
  await assert.rejects(() => peabiru.matchTrace(net, TWO, { mode: "WALK" }), {
    name: "UnsupportedError", message: 'mode "WALK" in matchTrace() is not supported by peabiru: traces are matched to the streets of cars ("CAR").',
  });
  await assert.rejects(async () => peabiru.matchTrace(await sampleNetwork(), TWO, { output: "directions" }), /built without them.*streetNames: true/);
});

test("ids that are numbers are told apart", async () => {
  const net = await sampleNetwork();
  const call = { output: "points" };
  const ids = async (id, points) => {
    const trace = id.flatMap((trace_id) => [{ trace_id, lon: -46.9, lat: -23.9 }, { trace_id, lon: -46.91, lat: -23.9 }]);
    return [...new Set((await peabiru.matchTrace(net, points ? points(id) : trace, { ...call, onWarning: () => {} })).map((r) => r.trace_id))];
  };
  assert.deepEqual(await ids([7, 2 ** 53 - 1, 0.5, 1e5, -0]), ["7", "9007199254740991", "0.5", "100000", "0"]);
  assert.deepEqual(await ids([2n ** 53n + 1n, 2n ** 53n]), ["9007199254740993", "9007199254740992"]);
  assert.deepEqual(await ids([5n], (id) => ({ lon: [1, 2], lat: [1, 1], trace_id: BigInt64Array.of(id[0], id[0]) })), ["5"]);
  await assert.rejects(ids([1, 2 ** 53]), { name: "RangeError", message: /the number 9007199254740992, too large to be exact/ });
  await assert.rejects(ids([1, -Infinity]), { name: "RangeError", message: /An id of 'trace' is the number -Infinity, too large/ });
  for (const none of [NaN, null, undefined, " "]) {
    await assert.rejects(ids(["a", none]), { message: /The trace_id is missing in row 3/ });
  }
  // NaN is no id, and one that is not needed is not looked at
  const feature = (properties) => ({ type: "Feature", properties, geometry: { type: "LineString", coordinates: [[1, 2], [1, 3]] } });
  const lines = (features) => ids([], () => ({ type: "FeatureCollection", features }));
  assert.deepEqual(await lines([feature({ id: NaN, name: "a" }), feature({ id: 5, name: Infinity })]), ["a", "5"]);
  await assert.rejects(lines([feature({ id: 2 ** 60 })]), { message: /too large to be exact/ });
});
