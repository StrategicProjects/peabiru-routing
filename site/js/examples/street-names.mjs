// The names of the streets a car itinerary goes along.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import * as peabiru from "peabiru";
import { parsePoints } from "./sample.mjs";

const points = parsePoints(await readFile("spo_points.csv", "utf8"));
const point = (i) => ({ id: [points.id[i]], lon: [points.lon[i]], lat: [points.lat[i]] });

// ANCHOR: names
const named = await peabiru.buildNetwork({ pbf: await readFile("spo_osm.pbf"), streetNames: true });
const trip = await peabiru.detailedItineraries(named, point(0), point(20), { mode: "CAR", osmLinkIds: true });
const along = await peabiru.streetEdges(named, trip.features[0].properties.edge_id_list);
for (const e of along.slice(8, 16)) {
  console.log(e.name, "|", e.destination, "|", e.highway, "|", e.ramp, "|", `${e.length_m.toFixed(0)} m`);
}
// ANCHOR_END: names

console.log(along[along.length - 1]);

named.free();

// checks, not shown in the documentation
assert.ok(along.slice(8, 16).some((e) => e.ramp && e.destination !== null));
assert.ok(along.slice(8, 16).some((e) => e.name !== null));
