// A public transport scenario: a new network with the timetable changed,
// compared with the one it came from.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import * as peabiru from "peabiru";
import { parsePoints } from "./sample.mjs";

const network = await peabiru.buildNetwork({
  pbf: await readFile("spo_osm.pbf"),
  gtfs: [{ name: "spo_gtfs.zip", data: await readFile("spo_gtfs.zip") }],
});
const points = parsePoints(await readFile("spo_points.csv", "utf8"));

// ANCHOR: apply
const scenario = await peabiru.applyTransitScenario(network, [
  // twice the departures of line 7 in the morning
  { type: "scale_frequency", routeId: "CPTM L07", factor: 2, start: "06:00", end: "10:00" },
  // line 10 runs 20% faster
  { type: "adjust_speed", routeId: "CPTM L10", factor: 1.2 },
  // one direction of line 11 is taken out
  { type: "remove_trips", routeId: "CPTM L11", directionId: 1 },
]);
for (const m of await peabiru.transitScenarioSummary(scenario)) {
  console.log(m.modification, m.type, m.route_id, `${m.patterns} patterns,`, m.departures_before, "->", m.departures_after, "departures");
}
// ANCHOR_END: apply

// ANCHOR: supply
const routes = ["CPTM L07", "CPTM L10", "CPTM L11"];
for (const [name, net] of [["before", network], ["after", scenario]]) {
  const supply = await peabiru.transitSupply(net, { date: "2019-05-13" });
  for (const r of supply.filter((s) => routes.includes(s.route_id))) {
    console.log(name, r.route_id, r.direction_id, `${r.trips} trips, every ${r.headway_mean.toFixed(0)} s, ${r.running_time_median / 60} min`);
  }
}
// ANCHOR_END: supply

// ANCHOR: matrix
// every route 30% faster
const allRoutes = [...new Set((await peabiru.transitPatterns(network)).patterns.map((p) => p.route_id))];
const faster = await peabiru.applyTransitScenario(network, { type: "adjust_speed", routeId: allRoutes, factor: 1.3 });
const options = { mode: ["WALK", "TRANSIT"], departureDatetime: "2019-05-13 14:00:00", timeWindow: 30, seed: 1 };
for (const [name, net] of [["before", network], ["after", faster]]) {
  const t = (await peabiru.travelTimeMatrix(net, points, points, options)).travel_time_p50;
  console.log(name, `mean ${(t.reduce((s, v) => s + v, 0) / t.length).toFixed(2)} min`);
}
// ANCHOR_END: matrix

// ANCHOR: error
try {
  await peabiru.applyTransitScenario(network, { type: "remove_trips", routeId: "CPTM L07", start: "03:00", end: "03:30" });
} catch (e) {
  console.log(e.message);
}
// ANCHOR_END: error

// ANCHOR: free
// each network is freed on its own
faster.free();
scenario.free();
// ANCHOR_END: free
assert.equal((await peabiru.transitScenarioSummary(network)).length, 0);
network.free();
