// buildNetwork({ streetNames: true }) and streetEdges(). The values are the
// core's, tested there; these check the JavaScript layer, inline and on
// workers.

import assert from "node:assert/strict";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { read, sampleNetwork, samplePoints } from "./helpers.mjs";

const COLUMNS = ["edge_id", "osm_id", "name", "ref", "destination", "destination_ref", "junction_ref", "highway", "class", "roundabout", "ramp", "length_m"];
const TEXTS = COLUMNS.slice(2, 8);
const input = () => ({ pbf: read("spo_osm.pbf"), gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }] });
const pts = samplePoints();
const point = (i) => ({ id: [pts.id[i]], lon: [pts.lon[i]], lat: [pts.lat[i]] });
const silent = { onWarning: (m) => assert.fail(`warned: ${m}`) };

let network;
const namedNetwork = async () => (network ??= await peabiru.buildNetwork({ ...input(), streetNames: true }));

test("streetEdges gives a row per id, in the order given", async () => {
  const net = await namedNetwork();
  const x = await peabiru.streetEdges(net, [172, 83, 172], silent);
  assert.deepEqual(Object.keys(x[0]), COLUMNS);
  assert.deepEqual(x.map((e) => e.edge_id), [172, 83, 172]);
  assert.deepEqual(x[0], x[2]);
  assert.deepEqual(x[1], {
    edge_id: 83, osm_id: 8579169, name: "Rua Conselheiro Furtado", ref: null, destination: "Cambuci;Paraiso;Aclima\u00e7\u00e3o",
    destination_ref: null, junction_ref: null, highway: "tertiary", class: "TERTIARY", roundabout: false, ramp: false, length_m: 32.398,
  });
  assert.deepEqual([x[0].name, x[0].highway, x[0].class, x[0].ramp], [null, "trunk_link", "OTHER", true]);
  for (const same of [Int32Array.of(172, 83, 172), Float64Array.of(172, 83, 172), "[172, 83, 172]", ["[172,83,172]"]]) {
    assert.deepEqual(await peabiru.streetEdges(net, same), x);
  }
  // no ids, no rows
  for (const none of [[], new Uint32Array(0), "[]", "[ ]"]) assert.deepEqual(await peabiru.streetEdges(net, none), []);
});

test("streetEdges takes the edge_id_list of an itinerary", async () => {
  const net = await namedNetwork();
  const trip = await peabiru.detailedItineraries(net, point(0), point(20), { mode: "CAR", osmLinkIds: true });
  assert.equal(trip.features.length, 1);
  const { edge_id_list: listed, osm_id_list: ways } = trip.features[0].properties;
  const ids = JSON.parse(listed);
  const x = await peabiru.streetEdges(net, listed);
  assert.deepEqual(x.map((e) => e.edge_id), ids);
  assert.deepEqual(x, await peabiru.streetEdges(net, ids));
  assert.ok(x.some((e) => e.destination === "Zona Sul;Av. 23 de Maio;Zona Oeste"));
  assert.ok(x.filter((e) => e.name !== null).length > 10);
  assert.ok(x.every((e) => e.ramp === (e.highway ?? "").endsWith("_link")));
  // the ways of the itinerary, which lists once a way followed for several edges
  assert.deepEqual(x.map((e) => e.osm_id).filter((w, i, all) => w !== all[i - 1]), JSON.parse(ways));
  // the same edges as the street network's
  const { edges } = await peabiru.streetNetworkToSf(net);
  const at = new Map(edges.features.map((f) => [f.properties.edge_index, f.properties]));
  for (const e of x) {
    const p = at.get(e.edge_id);
    assert.deepEqual([e.osm_id, e.class, e.length_m], [p.osm_id, p.street_class, p.length]);
  }
});

test("a network without street names warns and gives the rest", async () => {
  const plain = await sampleNetwork();
  const net = await namedNetwork();
  const warnings = [];
  const x = await peabiru.streetEdges(plain, [172, 83], { onWarning: (m) => warnings.push(m) });
  assert.equal(warnings.length, 1);
  assert.match(warnings[0], /built without street names.*streetNames: true/);
  const y = await peabiru.streetEdges(net, [172, 83], silent);
  const none = Object.fromEntries([...TEXTS.map((c) => [c, null]), ["ramp", false]]);
  assert.deepEqual(x, y.map((e) => ({ ...e, ...none })));
  assert.equal(plain.info().street_names, false);
  assert.equal(net.info().street_names, true);
});

test("streetEdges checks its arguments", async () => {
  const net = await namedNetwork();
  const n = net.info().edges;
  const refused = new RegExp(`^edgeIds: ${n} \\(number 2 of the list\\) is not an edge of the network`);
  for (const ids of [[1, n], `[1, ${n}]`]) await assert.rejects(() => peabiru.streetEdges(net, ids), { message: refused });
  for (const [ids, name, message] of [
    [[-1], "RangeError", "Element 1 is not >= 0"],
    [[1.5], "TypeError", "not close to an integer"],
    [[1, null], "RangeError", "Contains missing values"],
    [undefined, "TypeError", "not 'null'"],
    [true, "TypeError", "Must be of type 'integerish'"],
    ["1, 2", "RangeError", "Must be whole numbers, or one string"],
    ["[1, 2.5]", "RangeError", "Must be whole numbers, or one string"],
    ["[99999999999]", "TypeError", "not in integer range"],
    [["[1]", "[2]"], "RangeError", "Must have length 1"],
  ]) {
    await assert.rejects(() => peabiru.streetEdges(net, ids), { name, message: new RegExp(`'edgeIds' failed: .*${message.replace(/[[\]]/g, "\\$&")}`) });
  }
  await assert.rejects(() => peabiru.streetEdges({}, [1]), /network/);
  await assert.rejects(() => peabiru.streetEdges(net, [1], { names: true }), /unknown option 'names'/);
  await assert.rejects(() => peabiru.streetEdges(net, [1], { onWarning: "no" }), TypeError);
  const stopped = new AbortController();
  stopped.abort();
  await assert.rejects(() => peabiru.streetEdges(net, [1], { signal: stopped.signal }), { name: "AbortError" });
  for (const streetNames of [null, "yes", [true, true]]) {
    await assert.rejects(() => peabiru.buildNetwork({ ...input(), streetNames }), /streetNames/);
  }
});

test("street names are saved with the network, and kept by its workers and scenarios", async () => {
  const net = await namedNetwork();
  const plain = await sampleNetwork();
  const ids = Array.from({ length: net.info().edges }, (_, i) => i);
  const want = await peabiru.streetEdges(net, ids);
  const bytes = await net.toBytes();
  assert.equal(bytes[8], 2);
  // without names, the format of before
  assert.equal((await plain.toBytes())[8], 1);
  const loaded = await peabiru.loadNetwork(bytes);
  const pool = await peabiru.buildNetwork({ ...input(), streetNames: true, nThreads: 2 });
  const stops = [{ type: "add_stops", stops: [{ stopId: "new", lon: -46.6335, lat: -23.5505 }] }];
  for (const other of [loaded, pool]) {
    assert.deepEqual(other.info(), net.info());
    assert.deepEqual(await peabiru.streetEdges(other, ids, silent), want);
    assert.deepEqual(await other.toBytes(), bytes);
  }
  const scenario = await peabiru.applyTransitScenario(pool, stops);
  assert.ok(scenario.info().street_names);
  assert.ok((await peabiru.streetEdges(scenario, [83, 172], silent)).some((e) => e.name === "Rua Conselheiro Furtado"));
  for (const other of [scenario, loaded, pool]) other.free();
  // and they change no route
  assert.deepEqual(await peabiru.travelTimeMatrix(net, pts, pts, { mode: "CAR" }), await peabiru.travelTimeMatrix(plain, pts, pts, { mode: "CAR" }));
});
