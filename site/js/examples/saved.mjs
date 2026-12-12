// Keeping a network: its bytes written to a file and read back.
import assert from "node:assert/strict";

// ANCHOR: all
import { readFile, writeFile } from "node:fs/promises";
import * as peabiru from "peabiru";

const built = await peabiru.buildNetwork({
  pbf: await readFile("spo_osm.pbf"),
  gtfs: [{ name: "spo_gtfs.zip", data: await readFile("spo_gtfs.zip") }],
});
// ANCHOR: save
const bytes = await built.toBytes();
await writeFile("spo.network", bytes);
// ANCHOR_END: save
built.free();

// later, or in another program
// ANCHOR: load
const network = await peabiru.loadNetwork(await readFile("spo.network"), { nThreads: 2 });
console.log(`${network.info().stops} stops, ${network.workers} workers`);
// ANCHOR_END: load
// ANCHOR_END: all

// ANCHOR: refused
try {
  await peabiru.loadNetwork(bytes.subarray(0, 4096));
} catch (e) {
  console.log(e.message);
}
// ANCHOR_END: refused

assert.ok(bytes.length > 100_000);
network.free();
