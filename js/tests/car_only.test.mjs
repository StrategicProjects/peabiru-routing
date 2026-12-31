// buildNetwork({ carOnly: true }): car trips as on the whole network, and
// an error for everything else.

import assert from "node:assert/strict";
import { test } from "node:test";
import * as peabiru from "../lib/index.js";
import { DEPARTURE, read, samplePoints } from "./helpers.mjs";

const input = () => ({ pbf: read("spo_osm.pbf"), streetNames: true, carHierarchy: true });
const pts = samplePoints();
const few = { id: pts.id.slice(0, 3), lon: pts.lon.slice(0, 3), lat: pts.lat.slice(0, 3), jobs: [1, 2, 3] };

let built;
const networks = async () => (built ??= [await peabiru.buildNetwork(input()), await peabiru.buildNetwork({ ...input(), carOnly: true })]);

test("car trips are those of the whole network", async () => {
  const [every, cars] = await networks();
  const tables = async (net) => [
    await peabiru.drivingDirections(net, pts, pts, { allToAll: true, dropGeometry: true }),
    await peabiru.travelTimeMatrix(net, pts, pts, { mode: "CAR" }),
    await peabiru.findSnap(net, pts, { mode: "CAR" }),
  ];
  const want = await tables(every);
  assert.ok(want[0].length > 600);
  assert.equal(every.info().car_only, false);
  assert.equal(cars.info().car_only, true);
  assert.ok(cars.info().edges < every.info().edges);
  const pool = await peabiru.buildNetwork({ ...input(), carOnly: true, nThreads: 2 });
  const others = [pool];
  for (const mappable of [false, true]) {
    const bytes = await cars.toBytes({ mappable });
    await peabiru.verifyNetwork(bytes);
    others.push(await peabiru.loadNetwork(bytes));
  }
  for (const net of [cars, ...others]) {
    assert.deepEqual(net.info(), cars.info());
    assert.deepEqual(await tables(net), want);
  }
  for (const net of others) net.free();
});

test("other modes are an error on a network for cars alone", async () => {
  const [, cars] = await networks();
  const calls = [
    (o) => peabiru.travelTimeMatrix(cars, few, few, o),
    (o) => peabiru.accessibility(cars, few, few, { opportunitiesColnames: "jobs", cutoffs: 30, ...o }),
    (o) => peabiru.isochrone(cars, few, { cutoffs: [10], ...o }),
    (o) => peabiru.detailedItineraries(cars, few, few, o),
    (o) => peabiru.tripOptions(cars, few, few, o),
  ];
  for (const call of calls) {
    for (const mode of ["WALK", "BICYCLE"]) {
      await assert.rejects(() => call({ mode, departureDatetime: DEPARTURE }), new RegExp(`no streets for ${mode}: it was built for cars alone \\(carOnly\\)`));
    }
    for (const mode of [["WALK", "TRANSIT"], ["CAR", "TRANSIT"]]) {
      await assert.rejects(() => call({ mode, departureDatetime: DEPARTURE }), /no public transport: it was built for cars alone \(carOnly\)/);
    }
  }
  await assert.rejects(() => peabiru.findSnap(cars, few, { mode: "WALK" }), /no streets for WALK/);
  await assert.rejects(() => peabiru.applyTransitScenario(cars, [{ type: "scale_frequency", routeId: "CPTM L07", factor: 2 }]), /no public transport: it was built for cars alone \(carOnly\)/);
});

test("buildNetwork checks carOnly, and takes no feeds with it", async () => {
  for (const carOnly of [null, "yes", [true, true]]) {
    await assert.rejects(() => peabiru.buildNetwork({ ...input(), carOnly }), /carOnly/);
  }
  const gtfs = [{ name: "spo_gtfs.zip", data: read("spo_gtfs.zip") }];
  for (const more of [{}, { nThreads: 2 }]) {
    await assert.rejects(() => peabiru.buildNetwork({ ...input(), gtfs, carOnly: true, ...more }), /spo_gtfs.zip: a network for cars alone \(carOnly\) has no public transport/);
  }
});
