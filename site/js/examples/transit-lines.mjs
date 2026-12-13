// A public transport scenario with a new stop, a new route and trips sent
// another way.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import * as peabiru from "peabiru";

const network = await peabiru.buildNetwork({
  pbf: await readFile("spo_osm.pbf"),
  gtfs: [{ name: "spo_gtfs.zip", data: await readFile("spo_gtfs.zip") }],
});

// ANCHOR: apply
// the stops of bus route 2002-10
const stops = (await peabiru.transitPatterns(network)).pattern_stops.filter((s) => s.pattern === 0).map((s) => s.stop_id);

const lines = await peabiru.applyTransitScenario(network, [
  // a stop on a street the route does not pass
  { type: "add_stops", stops: [{ stopId: "new:1", lat: -23.54365, lon: -46.63264, stopName: "New stop" }] },
  // a route from the terminal to the end of 2002-10 by the new stop:
  // every 10 minutes in the morning, every 20 until 20:00, at 20 km/h
  {
    type: "add_route",
    routeId: "N1",
    routeShortName: "N1",
    stops: [stops[0], "new:1", stops[21]],
    headways: [
      { start: "06:00", end: "09:00", headway: 600 },
      { start: "09:00", end: "20:00", headway: 1200 },
    ],
    speed: 20,
  },
  // from 12:00 to 18:00 route 2002-10 goes from its third stop to its
  // sixth by the new stop, in 90 and 120 seconds, standing 15 s there
  { type: "reroute", routeId: "2002-10", fromStopId: stops[2], toStopId: stops[5], via: ["new:1"], times: [90, 120], dwell: 15, start: "12:00", end: "18:00" },
]);
for (const m of await peabiru.transitScenarioSummary(lines)) {
  console.log(m.modification, m.type, m.route_id, `${m.stops_added} stops, ${m.patterns} patterns,`, m.departures_before, "->", m.departures_after, "departures");
}
// ANCHOR_END: apply

// ANCHOR: patterns
const tables = await peabiru.transitPatterns(lines, { stopTimes: true });
for (const p of tables.patterns.slice(-2)) console.log("pattern", p.pattern, p.route_id, `${p.n_stops} stops`);
// the new route: its stops, the distance along the streets, the times
const times = tables.stop_times.filter((t) => t.trip_id === "N1:1");
for (const s of tables.pattern_stops.filter((s) => s.pattern === 36)) {
  const t = times[s.stop_sequence - 1];
  console.log(s.stop_sequence, s.stop_id, `${s.shape_dist.toFixed(0)} m,`, `${t.arrival} s`);
}
// ANCHOR_END: patterns

// ANCHOR: matrix
const terminal = [{ id: "terminal", lat: -23.5472, lon: -46.6296 }];
const newStop = [{ id: "new stop", lat: -23.5437, lon: -46.6326 }];
const options = { mode: ["WALK", "TRANSIT"], departureDatetime: "2019-05-13 14:00:00", timeWindow: 30, seed: 1, maxWalkTime: 10 };
for (const [name, net] of [["before", network], ["after", lines]]) {
  const t = await peabiru.travelTimeMatrix(net, terminal, newStop, options);
  console.log(name, t.travel_time_p50[0], "min");
}
// ANCHOR_END: matrix

assert.equal((await peabiru.transitScenarioSummary(network)).length, 0);
lines.free();
network.free();
