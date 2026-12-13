// transitSupply() and transitVehicles(): the JavaScript layer (options,
// rows, missing values), inline and on workers. The values are checked in
// the core, and made again from the tables of transitPatterns() by the
// Python tests.

import assert from "node:assert/strict";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { read, sampleNetwork } from "./helpers.mjs";

const DATE = "2019-05-13";
const COLUMNS = [
  "route_id", "route_short_name", "mode", "direction_id", "band", "band_start", "band_end", "trips", "first_departure",
  "last_departure", "headway_mean", "headway_max", "running_time_median", "running_time_p10", "running_time_p90",
  "distance", "speed_kmh", "vehicle_hours", "vehicle_km", "cycle_time", "vehicles", "cycle_assumed",
];

test("transitSupply: one row per route, direction and band", async () => {
  const net = await sampleNetwork();
  const x = await peabiru.transitSupply(net, { date: DATE });
  assert.ok(x.length > 0);
  assert.deepEqual(Object.keys(x[0]), COLUMNS);
  assert.ok(x.every((r) => r.band === 1 && r.band_start === 0 && r.band_end >= 86400 && r.trips > 0));
  assert.ok(x.every((r) => r.direction_id === null || r.direction_id === 0 || r.direction_id === 1));
  assert.ok(x.every((r) => typeof r.cycle_assumed === "boolean" && r.cycle_time >= r.running_time_median + 1200));
  for (const r of x) {
    // the mean headway is the span of the departures over the gaps
    if (r.trips > 1) {
      assert.ok(Math.abs(r.headway_mean - (r.last_departure - r.first_departure) / (r.trips - 1)) < 1e-9);
      assert.ok(r.headway_max >= r.headway_mean);
      if (r.headway_mean > 0) assert.equal(r.vehicles, Math.ceil(r.cycle_time / r.headway_mean - 1e-12));
    } else {
      assert.equal(r.headway_mean, null);
      assert.equal(r.headway_max, null);
      assert.equal(r.vehicles, null);
    }
    assert.ok(r.running_time_p10 <= r.running_time_median && r.running_time_median <= r.running_time_p90);
    assert.equal(r.distance === null, r.vehicle_km === null);
  }
  // the departures are those of the periods of the frequency trips
  const { trips, frequencies } = await peabiru.transitPatterns(net);
  assert.ok(trips.every((t) => t.frequency));
  assert.ok(x.reduce((n, r) => n + r.trips, 0) <= frequencies.reduce((n, f) => n + Math.ceil((f.end - f.start) / f.headway), 0));

  const same = await peabiru.transitSupply(net, { date: new Date(2019, 4, 13), by: ["direction_id", "route_id"], layover: 600, timeBands: null });
  assert.deepEqual(same, x);

  const bands = await peabiru.transitSupply(net, { date: DATE, timeBands: [["09:30", "12:00"], { start: "07:00", end: "09:30:00" }], layover: 0 });
  assert.deepEqual(new Set(bands.map((r) => r.band)), new Set([1, 2]));
  assert.ok(bands.filter((r) => r.band === 2).every((r) => r.band_start === 25200 && r.band_end === 34200 && r.first_departure >= 25200 && r.last_departure < 34200));

  const routes = await peabiru.transitSupply(net, { date: DATE, by: "route_id" });
  assert.deepEqual(Object.keys(routes[0]), COLUMNS.filter((c) => c !== "direction_id"));
  assert.ok(routes.every((r) => r.cycle_time === null && r.vehicles === null && r.cycle_assumed === null));
  const patterns = await peabiru.transitSupply(net, { date: DATE, by: "pattern" });
  assert.deepEqual(Object.keys(patterns[0]), ["pattern", ...COLUMNS.filter((c) => c !== "direction_id")]);
  assert.ok(patterns.every((r) => r.cycle_assumed === true && r.cycle_time === 2 * r.running_time_median + 1200));
  const total = (rows) => rows.reduce((n, r) => n + r.trips, 0);
  assert.equal(total(routes), total(x));
  assert.equal(total(patterns), total(x));

  assert.deepEqual(await peabiru.transitSupply(net, { date: "2031-01-01" }), []);
});

test("transitSupply checks its options", async () => {
  const net = await sampleNetwork();
  const bad = [
    [{}, /'date'/],
    [{ date: 20190513 }, /'date'/],
    [{ date: "13/05/2019" }, /YYYY-MM-DD/],
    [{ date: "2019-02-30" }, /logically invalid/],
    [{ date: [DATE, DATE] }, /'date'/],
    [{ date: DATE, by: "trip_id" }, /'by' must be/],
    [{ date: DATE, by: ["pattern", "route_id"] }, /'by' must be/],
    [{ date: DATE, layover: -1 }, /layover/],
    [{ date: DATE, layover: 1.5 }, /layover/],
    [{ date: DATE, timeBands: "07:00" }, /timeBands/],
    [{ date: DATE, timeBands: [] }, /at least one band/],
    [{ date: DATE, timeBands: [["07:00", "08:00", "09:00"]] }, /pairs/],
    [{ date: DATE, timeBands: [["7h", "08:00"]] }, /time of day/],
    [{ date: DATE, timeBands: [[7, 8]] }, /time of day/],
    [{ date: DATE, timeBands: [["08:00", "08:00"]] }, /band 1 ends/],
    [{ date: DATE, timeBands: [["07:00", "09:00"], ["08:00", "10:00"]] }, /bands 1 and 2 overlap/],
    [{ date: DATE, time_bands: [] }, /unknown option/],
  ];
  for (const [options, message] of bad) await assert.rejects(peabiru.transitSupply(net, options), message, JSON.stringify(options));
  await assert.rejects(peabiru.transitSupply({}, { date: DATE }), /network/i);
});

test("transitVehicles: the trips of each vehicle, the vehicles along the day and the summary", async () => {
  const net = await sampleNetwork();
  const x = await peabiru.transitVehicles(net, { date: DATE });
  assert.deepEqual(Object.keys(x), ["blocks", "in_service", "summary"]);
  const { blocks, in_service: inService, summary } = x;
  assert.deepEqual(Object.keys(blocks[0]), ["vehicle", "route_id", "block_id", "trip_id", "pattern", "departure", "arrival", "from_stop_id", "to_stop_id", "order"]);
  assert.deepEqual(Object.keys(inService[0]), ["route_id", "time", "vehicles"]);
  assert.deepEqual(Object.keys(summary[0]), ["route_id", "trips", "vehicles", "peak_vehicles", "peak_time", "vehicle_hours", "layover_hours"]);
  // vehicles from 1, their trips in order, each leaving from where the last ended
  let last = null;
  for (const b of blocks) {
    if (last && last.vehicle === b.vehicle) {
      assert.equal(b.order, last.order + 1);
      assert.ok(b.departure >= last.arrival);
      assert.equal(b.from_stop_id, last.to_stop_id);
      assert.equal(b.route_id, last.route_id);
    } else {
      assert.equal(b.vehicle, last ? last.vehicle + 1 : 1);
      assert.equal(b.order, 1);
    }
    assert.equal(b.block_id, null);
    last = b;
  }
  const all = summary[summary.length - 1];
  assert.equal(all.route_id, null);
  assert.ok(summary.slice(0, -1).every((r) => typeof r.route_id === "string" && r.peak_vehicles <= r.vehicles));
  assert.equal(all.trips, blocks.length);
  assert.equal(all.vehicles, last.vehicle);
  assert.equal(summary.slice(0, -1).reduce((n, r) => n + r.vehicles, 0), all.vehicles);
  const hours = blocks.reduce((n, b) => n + b.arrival - b.departure, 0) / 3600;
  assert.ok(Math.abs(all.vehicle_hours - hours) < 1e-9 * hours);
  // the supply counts the same trips and hours
  const supply = await peabiru.transitSupply(net, { date: DATE });
  assert.equal(supply.reduce((n, r) => n + r.trips, 0), all.trips);
  assert.ok(Math.abs(supply.reduce((n, r) => n + r.vehicle_hours, 0) - hours) < 1e-9 * hours);
  // in service: the trips under way at each time, per route and for all
  const total = inService.filter((r) => r.route_id === null);
  assert.equal(inService.length, total.length * summary.length);
  for (const [i, r] of total.entries()) {
    if (i > 0) assert.equal(r.time, total[i - 1].time + 300);
    if (i % 40 === 0) assert.equal(r.vehicles, blocks.filter((b) => b.departure <= r.time && r.time < b.arrival).length);
  }
  assert.equal(blocks.filter((b) => b.departure <= all.peak_time && all.peak_time < b.arrival).length, all.peak_vehicles);
  assert.ok(total.every((r) => r.vehicles <= all.peak_vehicles));

  const fleet = (v) => v.summary[v.summary.length - 1].vehicles;
  const slow = await peabiru.transitVehicles(net, { date: DATE, layover: 600, resolution: 3600 });
  const near = await peabiru.transitVehicles(net, { date: new Date(2019, 4, 13), terminalRadius: 500 });
  assert.ok(fleet(near) < fleet(x) && fleet(x) < fleet(slow));
  assert.ok(slow.in_service.every((r) => r.time % 3600 === 0));
  assert.deepEqual(await peabiru.transitVehicles(net, { date: "2031-01-01" }), { blocks: [], in_service: [], summary: [] });

  const bad = [
    [{}, /'date'/],
    [{ date: "2019-13-01" }, /logically invalid/],
    [{ date: DATE, layover: -1 }, /layover/],
    [{ date: DATE, resolution: 0 }, /resolution/],
    [{ date: DATE, resolution: 0.5 }, /resolution/],
    [{ date: DATE, terminalRadius: -1 }, /terminalRadius/],
    [{ date: DATE, terminalRadius: Infinity }, /terminalRadius/],
    [{ date: DATE, terminal_radius: 3 }, /unknown option/],
  ];
  for (const [options, message] of bad) await assert.rejects(peabiru.transitVehicles(net, options), message, JSON.stringify(options));
  await assert.rejects(peabiru.transitVehicles({}, { date: DATE }), /network/i);
});

test("the same supply and vehicles on workers", async () => {
  const one = await sampleNetwork();
  const net = await peabiru.buildNetwork({
    pbf: read("spo_osm.pbf"),
    gtfs: [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }],
    nThreads: 2,
  });
  try {
    const supply = { date: DATE, timeBands: [["05:00", "09:00"], ["09:00", "16:00"]], by: "pattern" };
    assert.deepEqual(await peabiru.transitSupply(net, supply), await peabiru.transitSupply(one, supply));
    const vehicles = { date: DATE, layover: 120, terminalRadius: 300 };
    assert.deepEqual(await peabiru.transitVehicles(net, vehicles), await peabiru.transitVehicles(one, vehicles));
    await assert.rejects(peabiru.transitSupply(net, { date: DATE, timeBands: [["08:00", "08:00"]] }), /band 1 ends/);
  } finally {
    net.free();
  }
});

test("transitSupply says when routes have no direction_id", async (t) => {
  // every route of the sample has directions: nothing is said
  const net = await sampleNetwork();
  const quiet = [];
  const rows = await peabiru.transitSupply(net, { date: DATE, onWarning: (w) => quiet.push(w) });
  assert.deepEqual(quiet, []);
  assert.ok(rows.every((r) => r.direction_id !== null));
  await assert.rejects(peabiru.transitSupply(net, { date: DATE, onWarning: 1 }), /onWarning/);

  // the feed of the Trensurb, in Porto Alegre, has none: the directory
  // PEABIRU_POA names (a .pbf and its GTFS .zip files), when there is one
  const dir = process.env.PEABIRU_POA;
  if (!dir || !existsSync(dir)) {
    t.diagnostic("the Porto Alegre part was skipped: PEABIRU_POA does not name a directory");
    return;
  }
  const files = readdirSync(dir).sort();
  const input = {
    pbf: readFileSync(join(dir, files.find((f) => f.endsWith(".pbf")))),
    gtfs: files.filter((f) => f.endsWith(".zip")).map((f) => ({ name: f, data: readFileSync(join(dir, f)) })),
  };
  for (const nThreads of [1, 2]) {
    const poa = await peabiru.buildNetwork({ ...input, nThreads });
    try {
      const said = [];
      const supply = await peabiru.transitSupply(poa, { date: DATE, onWarning: (w) => said.push(w) });
      const without = [...new Set(supply.filter((r) => r.direction_id === null).map((r) => r.route_id))];
      assert.ok(without.length > 0);
      assert.equal(said.length, 1);
      assert.ok(said[0].startsWith(`${without.length} route`), said[0]);
      assert.match(said[0], /trips without direction_id/);
      assert.match(said[0], /Use by: "pattern" for rows of one direction, and transitVehicles\(\)/);
      assert.ok(supply.filter((r) => r.direction_id === null).every((r) => r.cycle_assumed === true));
      assert.deepEqual(Object.keys(supply[0]), COLUMNS);
      // the groups that do not tell directions apart say nothing
      for (const by of ["route_id", "pattern"]) {
        const none = [];
        await peabiru.transitSupply(poa, { date: DATE, by, onWarning: (w) => none.push(w) });
        assert.deepEqual(none, []);
      }
    } finally {
      poa.free();
    }
  }
});
