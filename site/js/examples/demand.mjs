// A table of demand loaded on the public transport of the sample: what
// became of each pair, the load along a line, the stops and the routes,
// the load of each trip, and the load against the capacity of the vehicles,
// also as a limit.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import * as peabiru from "peabiru";
import { parsePoints } from "./sample.mjs";

/** Print rows (objects) as an aligned table of the given columns, numbers to `digits` decimals. */
function show(rows, columns, digits = 1) {
  const text = (v) => (typeof v === "number" && !Number.isInteger(v) ? v.toFixed(digits) : String(v));
  const cells = [columns, ...rows.map((r) => columns.map((c) => text(r[c])))];
  const width = columns.map((_, k) => Math.max(...cells.map((r) => r[k].length)));
  for (const r of cells) console.log(r.map((v, k) => v.padEnd(width[k])).join("  ").trimEnd());
}

// ANCHOR: setup
const network = await peabiru.buildNetwork({
  pbf: await readFile("spo_osm.pbf"),
  gtfs: [{ name: "spo_gtfs.zip", data: await readFile("spo_gtfs.zip") }],
});
const points = parsePoints(await readFile("spo_points.csv", "utf8"));

// from every point to every other, as many trips as a made-up rule gives
const demand = [];
points.id.forEach((from, i) => points.id.forEach((to, j) => {
  if (i !== j) demand.push({ from_id: from, to_id: to, trips: 5 + ((i * 7 + j * 3) % 20) });
}));

const loads = await peabiru.assignDemand(network, demand, points, points, {
  departureDatetime: "2019-05-13 14:00:00", timeWindow: 60,
});
console.log(Object.keys(loads));
// ANCHOR_END: setup

// ANCHOR: pairs
const sum = (rows, k) => rows.reduce((a, r) => a + r[k], 0);
const { pairs } = loads;
console.log(["trips", "assigned", "direct", "unassigned"].map((k) => `${k} ${sum(pairs, k).toFixed(1)}`).join(", "));
show(pairs.filter((p) => p.assigned > 0).slice(0, 3),
  ["trips", "assigned", "direct", "unassigned", "travel_time", "rides", "wait_time", "walk_time", "ride_time"]);
// ANCHOR_END: pairs

// ANCHOR: line
// the pattern with the most passenger-segments
const total = new Map();
for (const s of loads.segments) total.set(s.pattern, (total.get(s.pattern) ?? 0) + s.load);
const busiest = [...total].reduce((a, b) => (b[1] > a[1] ? b : a))[0];

// its stops, each with the load of the segment that starts there
const load = new Map(loads.segments.filter((s) => s.pattern === busiest).map((s) => [s.stop_sequence, s.load]));
const { pattern_stops } = await peabiru.transitPatterns(network);
const line = pattern_stops
  .filter((s) => s.pattern === busiest)
  .map((s) => ({ pattern: s.pattern, stop_sequence: s.stop_sequence, stop_id: s.stop_id, load: load.get(s.stop_sequence) ?? 0 }));
show(line.slice(8, 14), ["pattern", "stop_sequence", "stop_id", "load"]);
// ANCHOR_END: line

// ANCHOR: stops-routes
const by = (k) => (a, b) => b[k] - a[k];
show([...loads.stops].sort(by("boardings")).slice(0, 3), ["stop_id", "boardings", "alightings", "transfers_in", "first_boardings"]);
show([...loads.routes].sort(by("boardings")).slice(0, 3), ["route_id", "direction_id", "boardings", "passenger_hours", "max_load"]);
// ANCHOR_END: stops-routes

// ANCHOR: sums
const near = (a, b) => Math.abs(a - b) < 1e-6;
console.log(
  near(sum(loads.stops, "first_boardings"), sum(pairs, "assigned")),
  near(sum(loads.stops, "boardings"), sum(loads.routes, "boardings")),
  pairs.every((p) => near(p.assigned + p.direct + p.unassigned, p.trips)),
);
// ANCHOR_END: sums

// ANCHOR: methods
const shared = await peabiru.assignDemand(network, demand, points, points, {
  method: "frequency_share", departureDatetime: "2019-05-13 14:00:00", timeWindow: 60,
});
for (const [name, t] of [["shortest", loads], ["frequency_share", shared]]) {
  console.log(name, ["assigned", "direct", "unassigned"].map((k) => `${k} ${sum(t.pairs, k).toFixed(1)}`).join(", "));
}

// the routes of both, side by side
const key = (r) => `${r.route_id} ${r.direction_id}`;
const other = new Map(loads.routes.map((r) => [key(r), r]));
const both = shared.routes.map((r) => ({
  route_id: r.route_id,
  direction_id: r.direction_id,
  boardings_shortest: other.get(key(r))?.boardings ?? 0,
  boardings_share: r.boardings,
  max_load_shortest: other.get(key(r))?.max_load ?? 0,
  max_load_share: r.max_load,
}));
show(both.sort(by("boardings_share")), Object.keys(both[0]));
// ANCHOR_END: methods

// ANCHOR: trips
const byTrip = await peabiru.assignDemand(network, demand, points, points, {
  departureDatetime: "2019-05-13 14:00:00", timeWindow: 60, byTrip: true,
});
show([...byTrip.trips].sort(by("load")).slice(0, 4),
  ["route_id", "trip_id", "frequency_start", "from_stop_id", "to_stop_id", "load"]);
// summed over the trips, the loads of the segments
const perSegment = new Map();
for (const t of byTrip.trips) {
  const k = `${t.pattern} ${t.stop_sequence}`;
  perSegment.set(k, (perSegment.get(k) ?? 0) + t.load);
}
console.log(loads.segments.every((s) => near(perSegment.get(`${s.pattern} ${s.stop_sequence}`), s.load)));
// ANCHOR_END: trips

// ANCHOR: capacity
const loaded = await peabiru.assignDemand(network, demand, points, points, {
  departureDatetime: "2019-05-13 14:00:00", timeWindow: 60, byTrip: true,
  capacity: [{ mode: "SUBWAY", capacity: 1200 }, { mode: "BUS", capacity: 80 }],
});
show([...loaded.routes].sort(by("max_load_factor")).slice(0, 3),
  ["route_id", "direction_id", "max_load", "max_load_factor", "max_load_factor_from_stop_id", "max_load_factor_to_stop_id"], 2);
show([...loaded.trips].sort(by("load_factor")).slice(0, 3),
  ["route_id", "frequency_start", "from_stop_id", "load", "capacity", "load_factor"], 2);
// ANCHOR_END: capacity

// ANCHOR: limit
const limited = await peabiru.assignDemand(network, demand, points, points, {
  departureDatetime: "2019-05-13 14:00:00", timeWindow: 60,
  capacity: [{ mode: "SUBWAY", capacity: 300 }, { mode: "BUS", capacity: 20 }], capacityLimit: true,
});
// where travellers were left behind
show([...limited.stops].sort((a, b) => b.denied_boardings - a.denied_boardings || (a.stop_id < b.stop_id ? -1 : 1)).slice(0, 3),
  ["stop_id", "boardings", "denied_boardings", "denied_travellers"]);
// what it cost them: the trips refused, those not served, the extra minutes
const hit = limited.pairs.filter((p) => p.denied > 0);
console.log(`${sum(hit, "denied").toFixed(1)} of ${sum(limited.pairs, "assigned").toFixed(1)} trips refused at least once, ` +
  `${sum(limited.pairs, "not_served").toFixed(1)} not served`);
const extra = hit.filter((p) => p.extra_time !== null).map((p) => p.extra_time).sort((a, b) => a - b);
const at = (q) => extra[Math.min(extra.length - 1, Math.floor(q * extra.length))];
console.log(`extra minutes of the pairs refused: median ${at(0.5).toFixed(1)}, 90th percentile ${at(0.9).toFixed(1)}, largest ${extra.at(-1).toFixed(1)}`);
// ANCHOR_END: limit

assert.ok(loaded.segments.every((s) => s.load_factor === s.load / s.capacity));
assert.ok(limited.segments.every((s) => s.load_factor <= 1 + 1e-9) && hit.length > 0);
assert.ok(sum(pairs, "assigned") > 0 && line.some((s) => s.load > 0));
assert.ok(shared.pairs.every((p) => [p.assigned, p.direct, p.unassigned].filter((v) => v === p.trips).length === 1));
