// Tables given as columns whose lengths differ: an error that names the two
// columns, and not rows left without a value.

import { test } from "node:test";
import assert from "node:assert/strict";
import * as peabiru from "../lib/index.js";
import { sampleNetwork, samplePoints } from "./helpers.mjs";

const quiet = { onWarning() {} };

test("the columns of newCarspeeds and newLts are of one length", async () => {
  const network = await sampleNetwork();
  const points = samplePoints();
  const route = (options) => () => peabiru.travelTimeMatrix(network, points, points, { mode: "CAR", ...quiet, ...options });
  const differ = (table, a, b, n, m) => ({
    name: "RangeError",
    message: `Assertion on '${table}' failed: Columns '${a}' and '${b}' must have the same length, not ${n} and ${m}.`,
  });
  const good = { osm_id: [1, 2], max_speed: [10, 20], speed_type: ["km/h", "km/h"] };
  await route({ newCarspeeds: good })();
  await assert.rejects(route({ newCarspeeds: { ...good, max_speed: [10] } }), differ("newCarspeeds", "osm_id", "max_speed", 2, 1));
  await assert.rejects(route({ newCarspeeds: { ...good, osm_id: [1] } }), differ("newCarspeeds", "osm_id", "max_speed", 1, 2));
  await assert.rejects(route({ newCarspeeds: { ...good, speed_type: ["km/h"] } }), differ("newCarspeeds", "osm_id", "speed_type", 2, 1));
  await assert.rejects(route({ newCarspeeds: { ...good, max_speed: Float64Array.of(1, 2, 3) } }), differ("newCarspeeds", "osm_id", "max_speed", 2, 3));
  await route({ mode: "BICYCLE", newLts: { osm_id: [1, 2], lts: [1, 2] } })();
  await assert.rejects(route({ mode: "BICYCLE", newLts: { osm_id: [1, 2], lts: [1] } }), differ("newLts", "osm_id", "lts", 2, 1));
});

test("the columns of travelTimes and of the tables of allocateBudget() are of one length", async () => {
  const demand = { id: ["a", "b"], n: [1, 1] };
  const supply = { id: ["x"], n: [1] };
  const travelTimes = { from_id: ["a", "b"], to_id: ["x", "x"], travel_time_p50: [3, 4] };
  const fca = (t) => peabiru.floatingCatchment(null, demand, supply, { demandColname: "n", supplyColname: "n", cutoff: 10, travelTimes: t, ...quiet });
  await fca(travelTimes);
  await assert.rejects(() => fca({ ...travelTimes, travel_time_p50: [3] }), /'travelTimes' failed: Columns 'from_id' and 'travel_time_p50' must have the same length, not 2 and 1/);
  await assert.rejects(() => fca({ ...travelTimes, to_id: ["x"] }), /Columns 'from_id' and 'to_id'/);

  const curves = { group: ["a", "b"], marginal: [3, 2] };
  const groups = { group: ["a", "b"], total: [5, 5], w: [1, 2], ok: [true, true] };
  const allocate = (c, g, o = {}) => () => peabiru.allocateBudget(c, { budget: 1, groups: g, ...o });
  allocate(curves, groups, { weights: "w", eligible: "ok" })();
  assert.throws(allocate({ ...curves, marginal: [3] }, groups), /'curves' failed: Columns 'group' and 'marginal' must have the same length, not 2 and 1/);
  assert.throws(allocate(curves, { ...groups, total: [5] }), /'groups' failed: Columns 'group' and 'total'/);
  assert.throws(allocate(curves, { ...groups, w: [1] }, { weights: "w" }), /'groups' failed: Columns 'group' and 'w'/);
  assert.throws(allocate(curves, { ...groups, ok: [true] }, { eligible: "ok" }), /'groups' failed: Columns 'group' and 'ok'/);
});
