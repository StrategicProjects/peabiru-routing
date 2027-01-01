// Driving directions of a car trip on the sample network.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import * as peabiru from "peabiru";
import { parsePoints } from "./sample.mjs";

const points = parsePoints(await readFile("spo_points.csv", "utf8"));
const point = (i) => ({ id: [points.id[i]], lon: [points.lon[i]], lat: [points.lat[i]] });

// ANCHOR: steps
const network = await peabiru.buildNetwork({ pbf: await readFile("spo_osm.pbf"), streetNames: true });
const steps = await peabiru.drivingDirections(network, point(0), point(20), { dropGeometry: true });
for (const s of steps) {
  const way = [s.type, s.modifier].filter(Boolean).join(" ");
  console.log(`${way}: ${s.name ?? s.destination ?? "(no name)"}, ${s.distance} m`);
}
// ANCHOR_END: steps

// ANCHOR: row
console.log(steps[1]);
// ANCHOR_END: row

// ANCHOR: osrm
const [{ osrm }] = await peabiru.drivingDirections(network, point(0), point(20), { format: "osrm" });
const [route] = osrm.routes;
console.log(osrm.code, route.distance, route.duration, route.legs[0].summary);
console.log(route.legs[0].steps[1].maneuver);
// ANCHOR_END: osrm

// ANCHOR: hierarchy
const prepared = await peabiru.buildNetwork({ pbf: await readFile("spo_osm.pbf"), streetNames: true, carHierarchy: true });
const again = await peabiru.drivingDirections(prepared, point(0), point(20), { dropGeometry: true });
const seconds = (rows) => rows.reduce((sum, s) => sum + s.duration, 0);
console.log(prepared.info().car_hierarchy, seconds(again) === seconds(steps));
// ANCHOR_END: hierarchy

// ANCHOR: mappable
const bytes = await prepared.toBytes({ mappable: true });
await peabiru.verifyNetwork(bytes);
const loaded = await peabiru.loadNetwork(bytes);
const same = await peabiru.drivingDirections(loaded, point(0), point(20), { dropGeometry: true });
console.log(seconds(same) === seconds(steps));
// ANCHOR_END: mappable

// ANCHOR: cars
const cars = await peabiru.buildNetwork({ pbf: await readFile("spo_osm.pbf"), streetNames: true, carHierarchy: true, carOnly: true });
const every = await peabiru.buildNetwork({ pbf: await readFile("spo_osm.pbf"), streetNames: true });
const took = async (n) => seconds(await peabiru.drivingDirections(n, point(0), point(20), { dropGeometry: true }));
console.log(cars.info().car_only, (await took(cars)) === (await took(every)));
// ANCHOR_END: cars

// ANCHOR: roads
const marked = await peabiru.buildNetwork({ pbf: await readFile("spo_osm.pbf"), streetNames: true, roadFeatures: true });
const off = await peabiru.drivingDirections(marked, point(0), point(20), { avoid: ["toll", "unpaved"], dropGeometry: true });
const metres = (column) => off.reduce((sum, s) => sum + s[column], 0);
console.log(metres("distance"), metres("toll_distance"), metres("ferry_distance"), metres("unpaved_distance"));
console.log(off.every((s) => s.not_avoided === ""));
// ANCHOR_END: roads

// ANCHOR: surfaces
const slower = await peabiru.buildNetwork({ pbf: await readFile("spo_osm.pbf"), streetNames: true, surfaceSpeeds: { gravel: 0.5, cobble: 0.6, paved: 0.9 } });
console.log(await took(every), await took(slower));
// ANCHOR_END: surfaces
for (const n of [prepared, loaded, cars, every, marked, slower]) n.free();

network.free();

// checks, not shown in the documentation
assert.equal(steps[0].type, "depart");
assert.equal(steps.at(-1).type, "arrive");
assert.equal(route.legs[0].steps.length, steps.length);
assert.equal(steps.reduce((sum, s) => sum + s.duration, 0), route.duration);
