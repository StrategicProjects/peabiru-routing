// Map matching: the streets that the points of a drive follow, on the sample network.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import * as peabiru from "peabiru";
import { parsePoints } from "./sample.mjs";

// ANCHOR: route
const network = await peabiru.buildNetwork({ pbf: await readFile("spo_osm.pbf"), streetNames: true });
const ride = {
  lon: [-46.6295, -46.6290, -46.6291, -46.6309, -46.6330, -46.6351, -46.6368, -46.6387,
    -46.6407, -46.6426, -46.6445, -46.6454, -46.6434, -46.6434, -46.6416, -46.6409],
  lat: [-23.5560, -23.5547, -23.5559, -23.5563, -23.5564, -23.5564, -23.5562, -23.5559,
    -23.5555, -23.5552, -23.5544, -23.5530, -23.5527, -23.5511, -23.5503, -23.5499],
};
const [route] = await peabiru.matchTrace(network, ride, { dropGeometry: true });
const { edge_ids, ...rest } = route;
console.log(rest);
// ANCHOR_END: route

// ANCHOR: streets
const streets = await peabiru.streetEdges(network, edge_ids);
console.log(new Set(streets.map((s) => s.name).filter(Boolean)));
// ANCHOR_END: streets

// ANCHOR: points
const places = await peabiru.matchTrace(network, ride, { output: "points" });
console.log(places[1]);
// ANCHOR_END: points

// ANCHOR: directions
const steps = await peabiru.matchTrace(network, ride, { output: "directions", dropGeometry: true });
for (const s of steps) {
  const way = [s.type, s.modifier].filter(Boolean).join(" ");
  console.log(`${way}: ${s.name ?? s.destination ?? "(no name)"}, ${s.distance} m`);
}
// ANCHOR_END: directions

// ANCHOR: read
const gpx = `<gpx><trk><name>ride</name><trkseg>
  ${ride.lon.map((lon, k) => `<trkpt lat="${ride.lat[k]}" lon="${lon}"/>`).join("\n  ")}
</trkseg></trk></gpx>`;
console.log(peabiru.readTrace("ride.gpx", gpx)[0]);
const [same] = await peabiru.matchTrace(network, { name: "ride.gpx", data: gpx }, { dropGeometry: true });
console.log(same.trace_id, same.edge_ids === edge_ids);
// ANCHOR_END: read

// ANCHOR: line
const points = parsePoints(await readFile("spo_points.csv", "utf8"));
const point = (i) => ({ id: [points.id[i]], lon: [points.lon[i]], lat: [points.lat[i]] });
const trip = await peabiru.detailedItineraries(network, point(0), point(20), { mode: "CAR", osmLinkIds: true });
const [line] = await peabiru.matchTrace(network, trip, { gpsAccuracy: 5, dropGeometry: true });
console.log(line.edge_ids === trip.features[0].properties.edge_id_list);
// ANCHOR_END: line

// ANCHOR: gaps
const at = (k) => ({ lon: ride.lon[k], lat: ride.lat[k] });
const away = [{ lon: -46.660, lat: -23.570 }, { lon: -46.665, lat: -23.560 }, { lon: -46.660, lat: -23.550 }];
const gone = [...[0, 1, 2, 3, 4].map(at), ...away, ...[11, 12, 13, 14, 15].map(at)];
for (const s of await peabiru.matchTrace(network, gone, { dropGeometry: true })) {
  const what = s.matched ? `driven in ${s.duration} s` : "gap";
  console.log(`${s.stretch}: points ${s.first_point} to ${s.last_point}, ${s.distance} m, ${what}`);
}
// ANCHOR_END: gaps

// ANCHOR: osrm
const [{ osrm }] = await peabiru.matchTrace(network, ride, { output: "directions", format: "osrm" });
const [matching] = osrm.matchings;
console.log(osrm.code, matching.distance, matching.duration, matching.legs[0].summary);
console.log(osrm.tracepoints[1]);
// ANCHOR_END: osrm

network.free();

// checks, not shown in the documentation
assert.equal(route.matched, true);
assert.equal(line.edge_ids, trip.features[0].properties.edge_id_list);
assert.equal(same.edge_ids, edge_ids);
assert.equal(matching.legs[0].steps.length, steps.length);
assert.equal(places.length, ride.lon.length);
