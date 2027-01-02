// Type declarations of the peabiru package (lib/index.js), written by hand.
//
// The examples in the comments below are run by site/js/run_examples.mjs,
// after the setup in site/js/examples/sample-api.mjs (the `network` of the
// São Paulo sample, its `pbf` and `gtfs` bytes, and three `points`).

/**
 * The version of this package, such as `"0.1.0"`.
 *
 * ```js
 * console.log(peabiru.version);
 * ```
 */
export declare const version: string;

/**
 * The missing value (NA) of the `Int32Array` columns of the results:
 * -2147483648, the smallest 32-bit integer. The `Float64Array` columns use
 * `NaN`, and the string columns `null`.
 *
 * ```js
 * const ttm = await peabiru.travelTimeMatrix(network, points, points, {
 *   mode: ["WALK", "TRANSIT"], departureDatetime: "2019-05-13 14:00:00", seed: 42, percentiles: [5, 95],
 * });
 * const reached = ttm.travel_time_p05.filter((t) => t !== peabiru.NA_INT32).length;
 * console.log(reached, "of", ttm.from_id.length);
 * ```
 */
export declare const NA_INT32: -2147483648;

/** Where the WebAssembly module can be loaded from. */
export type InitInput =
  | string
  | URL
  | Request
  | Response
  | ArrayBuffer
  | ArrayBufferView
  | WebAssembly.Module
  | Promise<Response | ArrayBuffer | ArrayBufferView | WebAssembly.Module>;

/**
 * Load and compile the WebAssembly module, once: later calls resolve at
 * once. Without `input` the module is `pkg/peabiru_bg.wasm` next to the
 * package (read from the file in Node, fetched elsewhere, at a URL that
 * bundlers such as Vite and webpack 5 recognise). `input` loads it from
 * somewhere else: a URL (string or `URL`), a `Request` or `Response`, the
 * bytes, a compiled `WebAssembly.Module`, or a Promise of one of these.
 * `buildNetwork()` and `getGtfsErrors()` call it themselves, so it is only
 * needed to load the module from elsewhere, or before `coreVersion()`,
 * `readFareStructure()` or `writeFareStructure()`.
 *
 * ```js
 * await peabiru.init(); // or: await peabiru.init(new URL("/static/peabiru_bg.wasm", location.href))
 * console.log(peabiru.coreVersion());
 * ```
 */
export declare function init(input?: InitInput): Promise<void>;

/**
 * Load the WebAssembly module synchronously from its bytes or a compiled
 * `WebAssembly.Module` (nothing happens when it is already loaded). Some
 * browsers do not compile large modules synchronously on the main thread:
 * prefer `init()` there.
 *
 * ```js
 * peabiru.initSync(await readFile("node_modules/peabiru/pkg/peabiru_bg.wasm"));
 * console.log(peabiru.coreVersion());
 * ```
 */
export declare function initSync(module: ArrayBuffer | ArrayBufferView | WebAssembly.Module): void;

/**
 * The version of the Rust routing core compiled into the module. Throws
 * before the module is loaded (see `init()`).
 *
 * ```js
 * console.log(`package ${peabiru.version}, core ${peabiru.coreVersion()}`);
 * ```
 */
export declare function coreVersion(): string;

/**
 * The error thrown when a call asks for something peabiru does not do: an
 * `outputDir`, an expanded or arrival matrix by a street mode alone, or a
 * fare structure that names a fare calculator (a `type`) instead of fare
 * rules.
 * peabiru never ignores an option it cannot honour.
 *
 * ```js
 * try {
 *   await peabiru.travelTimeMatrix(network, points, points, { outputDir: "results" });
 * } catch (e) {
 *   console.log(e instanceof peabiru.UnsupportedError, e.name);
 * }
 * ```
 */
export declare class UnsupportedError extends Error {
  constructor(message: string);
  readonly name: "UnsupportedError";
}

/** Bytes of a file. */
export type Bytes = Uint8Array | ArrayBuffer | ArrayBufferView;

/** One GTFS feed: the `.zip` file's name and its bytes. */
export interface GtfsFeed {
  /**
   * The file name, such as `"poa_eptc.zip"`. It names the feed in messages
   * and, when the feed has no `feed_info.feed_id`, gives its feed id (the
   * name without `.zip`), which prefixes its stop ids. Names must be
   * distinct.
   */
  name: string;
  /** The bytes of the `.zip` file. */
  data: Bytes;
}

/** Receives each warning, as a string; by default `console.warn`. */
export type WarningHandler = (message: string) => void;

/** The input of `buildNetwork()`. */
export interface BuildNetworkInput {
  /** The OpenStreetMap extract: the bytes of a `.pbf` file. */
  pbf: Bytes;
  /**
   * The GTFS feeds, loaded in this order (default: none, a street network
   * only). A feed with errors of priority `HIGH` (see `getGtfsErrors()`)
   * is refused: the build rejects with an `Error` naming it.
   */
  gtfs?: GtfsFeed[];
  /**
   * An elevation raster, the bytes of a GeoTIFF file (default: none):
   * walking and cycling times then get the slope costs of `elevation`.
   * One band, north up, uncompressed or compressed with LZW, Deflate or
   * PackBits, in WGS 84 longitude and latitude (EPSG:4326), SIRGAS 2000
   * (4674), SAD69 (4618), Corrego Alegre (4225), their UTM zones used in
   * Brazil, SIRGAS 2000 / Brazil Polyconic (5880), WGS 84 / UTM (326xx,
   * 327xx) or Pseudo-Mercator (3857); other rasters are an error. Voids
   * and values beyond +/-3276.7 m are stored wrapped around, as 16-bit
   * decimetres, with a warning; in a projected raster, a street point
   * within nanometres of a pixel boundary reads the same pixel on every
   * machine, with a warning. With a raster, `travelTimeMatrix()`
   * never routes walking trips from the destinations.
   */
  tif?: Bytes;
  /**
   * The slope cost function when `tif` is given: `"TOBLER"` (default,
   * Tobler's hiking function), `"MINETTI"` (Minetti's energy cost of
   * walking) or `"NONE"`, in any case. Without `tif` it is `"NONE"`.
   */
  elevation?: string;
  /**
   * Keep the names of the streets with the network, for `streetEdges()` to
   * give and `drivingDirections()` and the directions of `matchTrace()`
   * to use (default false): of each
   * OpenStreetMap way, its `name`, `ref`, `destination`, `destination:ref`, `junction:ref` and `highway` tags. It
   * takes a little more memory and changes no result of the other
   * functions.
   */
  streetNames?: boolean;
  /**
   * Prepare the car trips of `drivingDirections()`, `detailedItineraries()`
   * and `tripOptions()` when the network is built, for them to take
   * milliseconds on a large network (default false): the network then holds a
   * hierarchy of its streets for cars, with the turn costs and the turn
   * restrictions inside. The travel times are the same with and without it, to
   * the second; where several ways take the same time another of them may be
   * given, so that streets and metres can differ. `matchTrace()` uses it
   * between points more than 1 km apart. Everything else searches without it:
   * travel time matrices, `accessibility()`, `isochrone()`, car trips to and
   * from public transport, and any call that changes the speeds of cars
   * (`newCarspeeds`, `carspeedScale`). A network to which a scenario adds
   * stops has none. The build takes longer (8.4 s instead of 5.1 for the
   * streets of Helsinki) and the network more memory (218 MB instead of 136),
   * in each worker that holds a copy of it.
  carHierarchy?: boolean;
  /**
   * Keep only the streets a car may use, with their names (`streetNames`)
   * and turn restrictions, for a smaller network on which only car trips
   * can be computed (default false). Of the streets of Helsinki, with their
   * names and the hierarchy, 66 MB of memory instead of 118 when loaded from
   * the bytes of `toBytes({ mappable: true })`. Car trips take the same time
   * as on a network of all the streets of the same `pbf`, to the second, and
   * start and end at the same places; where several ways take the same time
   * another of them may be given, and the edges have other ids. (Where a
   * network also has GTFS feeds, the stops cut the streets they are on and
   * the time of each part is rounded up to a whole second, so car trips take
   * longer: 1.5 seconds on average in Helsinki, and 19, with a minute and a
   * half at most, in Porto Alegre, where they pass more stops.) Whatever routes
   * on foot, by bicycle or by public transport rejects with an `Error` on such a network,
   * and so does building one with `gtfs`. `tif` is not used, since slopes do not
   * change the times of cars.
   */
  carOnly?: boolean;
  /**
   * Record which streets have a toll, are ferries or are unpaved, and let
   * cars take the ferries (default false). `drivingDirections()`, the
   * directions of `matchTrace()` and `detailedItineraries()` then say how
   * many metres of each there are, the option `avoid` of the first and the
   * last keeps car trips off them, and `streetEdges()` says which streets they
   * are and the surface of each. A toll is an OpenStreetMap way with
   * `toll=yes`; toll booths on a way without that tag do not count. Ferries
   * are the ways with `route=ferry`, which become streets for cars alone:
   * those whose `motorcar`, `motor_vehicle`, `vehicle` or `access` tag, the
   * first there is, lets cars on, and those with none of them, unless they
   * name only people on foot or by bicycle. A crossing takes the time of its
   * `duration` tag; without one it is made at 10 km/h when it is shorter than
   * 2 km, at 20 km/h below 8 km and at 30 km/h from there on. So is one whose
   * `duration` is not believed: it would be slower than 0.4 km/h (`10:00`,
   * which is ten hours, written for ten minutes) or faster than 100 km/h, or
   * the file has only a part of the way. These speeds and limits are peabiru's
   * own choice. No wait is added, and no point is linked to a ferry. Every
   * function may take them by car, so times and ways can change where there is
   * one, with nothing to avoid. Unpaved are the streets whose `surface` tag
   * (or `tracktype`, without it) is compacted earth, gravel or worse. A street
   * with neither tag is taken for unpaved by its class and by how many streets
   * there are around it: always when it is a `track` or `unclassified`; when
   * it is `service`, `residential`, `living_street` or `tertiary`, where there
   * are few. That is a guess.
   */
  roadFeatures?: boolean;
  /**
   * Slow cars down by the surface of the streets, in every function (default
   * false): `true`, or an object with the values to replace in the table
   * that does it (see `SurfaceSpeeds`).
   */
  surfaceSpeeds?: boolean | SurfaceSpeeds;
  /** Receives the warnings of the build (about the raster); by default `console.warn`. */
  onWarning?: WarningHandler;
  /**
   * Workers to route on. `1` (default): no workers, everything runs on the
   * calling thread. A whole number above 1: a pool of that many workers
   * (Web Workers in browsers, `worker_threads` in Node), each holding its
   * own copy of the network, all built at once. `0`, `null` or `Infinity`:
   * one worker per core (`navigator.hardwareConcurrency`, or Node's
   * `os.availableParallelism()`). Each worker costs about the memory of a
   * network built on the calling thread.
   */
  nThreads?: number | null;
  /**
   * Route in workers even with one thread, so that a call never blocks
   * the calling thread and can be aborted (default: `true` when
   * `nThreads` is given and is not 1, else `false`; must not be `false`
   * with more than one thread).
   */
  useWorkers?: boolean;
}

/**
 * Values to replace in the table of `surfaceSpeeds` of `buildNetwork()`, as
 * in `{ gravel: 0.7, bad: 30 }`. The speed of each street is multiplied by the
 * factor of its surface, above 0 and up to 1 (the lowest, when its `surface`
 * tag has several values), and is not above the highest speed of its
 * `smoothness` tag, km/h, above 0 (`Infinity` is no limit). Streets with no
 * tag of their surface that are taken for unpaved, by the rule of
 * `roadFeatures`, count as gravel. Ferries keep their times. The values are
 * peabiru's own choice, not measured speeds.
 */
export interface SurfaceSpeeds {
  /** Asphalt, concrete and the like (factor, default 1). */
  paved?: number;
  /** Paving stones, sett, bricks (factor, default 0.9). */
  roughPaved?: number;
  /** Cobblestones (factor, default 0.7). */
  cobble?: number;
  /** Compacted ground (factor, default 0.8). */
  compacted?: number;
  /** Gravel (factor, default 0.65). */
  gravel?: number;
  /** Earth (factor, default 0.55). */
  earth?: number;
  /** Sand, mud, snow (factor, default 0.35). */
  soft?: number;
  /** Highest speed of `smoothness=intermediate`, km/h (default 80). */
  intermediate?: number;
  /** Of `smoothness=bad` (default 40). */
  bad?: number;
  /** Of `smoothness=very_bad` (default 20). */
  veryBad?: number;
  /** Of `smoothness=horrible` (default 10). */
  horrible?: number;
  /** Of `smoothness=very_horrible` (default 5). */
  veryHorrible?: number;
  /** Of `smoothness=impassable` (default 5). */
  impassable?: number;
}

/** What the option `avoid` keeps car trips off. */
export type RoadFeature = "toll" | "ferry" | "unpaved";

/** What a car trip has of each, only on a network built with `roadFeatures: true`. */
export interface RoadFeatureMetres {
  /** Metres with a toll; null for an itinerary that is not by car. */
  toll_distance?: number | null;
  /** Metres on a ferry, as `toll_distance`. */
  ferry_distance?: number | null;
  /** Unpaved metres, as `toll_distance`. */
  unpaved_distance?: number | null;
  /**
   * What `avoid` asked for and could not be avoided, its names with `;`
   * between them, as in `"toll;ferry"`, and `""` when nothing was given up. It
   * is the same in every row of a trip.
   */
  not_avoided?: string;
}

/** Sizes of a network, from `network.info()`. */
export interface NetworkInfo {
  /** Street vertices, including those of the connectors of transit stops. */
  vertices: number;
  /** Directed street edges, including the connectors of transit stops. */
  edges: number;
  /** The slope cost function in use: `"TOBLER"`, `"MINETTI"` or `"NONE"`. */
  elevation: string;
  /** Whether the network keeps the names of its streets (`streetNames` of `buildNetwork()`), for `streetEdges()`, `drivingDirections()` and the directions of `matchTrace()`. */
  street_names: boolean;
  /** Whether the car trips of the network were prepared when it was built (`carHierarchy` of `buildNetwork()`). */
  car_hierarchy: boolean;
  /** Whether the network was built for cars alone (`carOnly` of `buildNetwork()`). */
  car_only: boolean;
  /** Whether the network knows its tolls, ferries and unpaved streets (`roadFeatures` of `buildNetwork()`), for `avoid`. */
  road_features: boolean;
  /** The GTFS feed ids, in loading order. */
  feeds: string[];
  /** Transit stops. */
  stops: number;
  /** Trip patterns. */
  patterns: number;
  /** GTFS services (calendars). */
  services: number;
  /** Whether any trip is frequency-based. */
  frequencies: boolean;
}

/**
 * A transport network: the street network and, when GTFS feeds were given,
 * the public transport layer, held in the memory of the WebAssembly module
 * (or, for a network with workers, in each worker) until `free()`. Built by
 * `buildNetwork()` or read by `loadNetwork()`; to send it to another Worker
 * or keep it between sessions, send or keep its bytes (`toBytes()`).
 *
 * ```js
 * console.log(network.info().stops, "stops,", network.workers, "workers");
 * console.log(await network.transitAvailability("2019-05-13"));
 * network.free();
 * ```
 */
export declare class Network {
  private constructor();
  /**
   * Release the network's memory and stop its workers; calls still running
   * on them reject. The network cannot be used afterwards. In Node, idle
   * workers do not keep a program alive, so a program may also end without
   * calling it.
   */
  free(): void;
  /** Number of workers of the network; 0 when it routes on the calling thread. */
  readonly workers: number;
  /** The sizes of the network (see `NetworkInfo`). */
  info(): NetworkInfo;
  /**
   * The number of services in the network and of those running on `date`
   * (a Date, read in local time, or a string `"YYYY-MM-DD"`): the check
   * the routing functions make on their departure date.
   */
  transitAvailability(date: Date | string): Promise<{ services: number; active: number }>;
  /**
   * The warnings of the build, which `buildNetwork()` also hands to
   * `onWarning`: those about the elevation raster (samples stored wrapped
   * around, beyond +/-3276.7 m, such as SRTM's -32768 voids, or equal to
   * the raster's no-data value; street points near a pixel boundary of a
   * projected raster).
   */
  buildWarnings(): string[];
  /**
   * The network as bytes, to keep (in a file, in IndexedDB, on a server)
   * and give to `loadNetwork()` later, in a fraction of the time of
   * building the network again: the streets, the public transport and the
   * walking tables between the stops, in peabiru's own format, which the
   * R and Python packages read and write too (`save_network()`,
   * `load_network()`). The bytes are about as many as the network takes
   * in memory, and the same each time for the same network. What the
   * routing functions keep in a network to make later calls faster is
   * not among them. A network with street names is saved in format 2 of
   * the bytes, one built with `carHierarchy` (with or without names, and
   * with the hierarchy), `carOnly` or `roadFeatures` in format 3, any other in format 1;
   * peabiru 0.1.10 and earlier read format 1 only. `signal` gives the call
   * up.
   *
   * With `mappable: true` the bytes are in format 4, which `loadNetwork()`
   * uses where they are instead of making the streets, their names and the
   * car hierarchy from them: loading takes milliseconds and about half the
   * memory, for some 10 to 20% more bytes. The R and Python packages and the
   * command line use such a file without reading it whole. The default is
   * `false`.
   *
   * ```js
   * const bytes = await network.toBytes();
   * await writeFile("city.network", bytes); // Node, from "node:fs/promises"
   * ```
   */
  toBytes(options?: { mappable?: boolean; signal?: AbortSignal }): Promise<Uint8Array>;
}

/** The options of `loadNetwork()`. */
export interface LoadNetworkOptions {
  /**
   * Receives the warnings of the build of the network that was saved
   * (default: `console.warn`); see `Network.buildWarnings()`.
   */
  onWarning?: WarningHandler;
  /** As in `buildNetwork()`: the workers to route on, each with its copy of the network (default 1). */
  nThreads?: number | null;
  /** As in `buildNetwork()` (default: `true` when `nThreads` is given and is not 1). */
  useWorkers?: boolean;
}

/**
 * Read a network from the bytes `Network.toBytes()` gave (or a file the R
 * or Python package saved), instead of building it again. Loads the
 * WebAssembly module first if needed. The network gives the same results
 * as the one that was saved, in every function. With workers, each reads
 * its own copy from the same bytes, which the network keeps to start a
 * worker again after an aborted call.
 *
 * Rejects with an `Error` when the bytes are not a saved network, are
 * incomplete, or were written in another version of the format (which a
 * release of peabiru may change; the message names both versions, and the
 * network is then built again and saved with the version in use). Bytes saved
 * without `mappable` are checked whole as they are read, so damaged ones are an
 * error too.
 *
 * Bytes saved with `mappable` (`toBytes({ mappable: true })`, or a file of
 * the R or Python package or the command line) are copied once into the
 * memory of the WebAssembly module and used there: the streets of Helsinki,
 * with their names and the car hierarchy, take 118 MB of it instead of 218.
 * Only their header and the lengths of their tables are checked. Damaged
 * ones may be loaded, and a call may then give a wrong answer or end in a
 * `WebAssembly.RuntimeError`, which can leave the module unusable: call
 * `verifyNetwork()` once on bytes that were copied or downloaded. Your own bytes are
 * not needed after loading (with workers, the network keeps a copy for them).
 *
 * ```js
 * const bytes = await network.toBytes(); // kept in a file, in IndexedDB, on a server
 * const net = await peabiru.loadNetwork(bytes, { nThreads: 2 });
 * console.log(net.info(), net.workers);
 * net.free();
 * ```
 */
export declare function loadNetwork(bytes: Bytes, options?: LoadNetworkOptions): Promise<Network>;

/**
 * Check all of the bytes of a saved network, of any format: resolves to
 * nothing when they are right, and rejects with an `Error` that says what is
 * wrong with them otherwise. `loadNetwork()` does not look at all of the bytes
 * saved with `mappable`, so call this once on those that were copied or
 * downloaded; it checks the others whole each time. Runs on the calling
 * thread (0.2 seconds for the streets of Helsinki with their car hierarchy) and
 * takes the memory of loading the network, which is free again when it ends.
 *
 * This finds damage. It cannot tell bytes made up on purpose, whose numbers
 * agree with each other and with their checksum, and the results of such bytes
 * may be wrong (car trips slower than the fastest, for one). If you distribute
 * network files, publish a cryptographic hash of them (such as SHA-256) or sign
 * them, and check that on the files you receive.
 *
 * ```js
 * const bytes = await network.toBytes({ mappable: true });
 * await peabiru.verifyNetwork(bytes);
 * const net = await peabiru.loadNetwork(bytes);
 * net.free();
 * ```
 */
export declare function verifyNetwork(bytes: Bytes): Promise<void>;

/**
 * Build a transport network from an OpenStreetMap extract, zero or more
 * GTFS feeds and an optional elevation raster, given as the bytes of the
 * files. Loads the WebAssembly module first if needed. Rejects when a file
 * cannot be read, and when a GTFS feed has errors of priority `HIGH`.
 *
 * ```js
 * const net = await peabiru.buildNetwork({ pbf, gtfs, nThreads: 2 });
 * console.log(net.info(), net.workers);
 * net.free();
 * ```
 *
 * The feeds load in array order, and nothing is written to disk.
 */
export declare function buildNetwork(input: BuildNetworkInput): Promise<Network>;

/** Numbers as a plain array or any typed array. */
export type Numbers = ArrayLike<number | null | undefined>;

/**
 * Points: columns `id`, `lon` and `lat` (WGS 84), or an array of
 * `{id, lon, lat}` objects. Ids that are not strings are converted with
 * `String()` (with a warning); points with missing coordinates (`null`,
 * `NaN`) are not routed (with a warning); duplicated ids are an error.
 * For `accessibility()`, the destinations also hold the opportunity
 * columns (or properties).
 */
export type Points =
  | { id: ArrayLike<string | number | null>; lon: Numbers; lat: Numbers; [column: string]: unknown }
  | Array<{ id: string | number | null; lon: number | null; lat: number | null; [column: string]: unknown }>;

/**
 * A date and clock time: a `Date` (its local date and clock time in the
 * JavaScript runtime's time zone), or a string `"YYYY-MM-DD HH:MM:SS"`
 * (also with `T`, or without seconds), taken as it reads, which is the
 * safer choice: the clock time of the GTFS feeds.
 */
export type DateTime = Date | string;

/** A table of a scenario: an object of columns, or an array of row objects. */
export type ScenarioTable = Record<string, ArrayLike<unknown>> | Array<Record<string, unknown>>;

/** A GeoJSON FeatureCollection (WGS 84). */
export interface GeoJsonFeatureCollection {
  type: "FeatureCollection";
  features: Array<{ type: "Feature"; properties: Record<string, unknown>; geometry: { type: string; coordinates: unknown } }>;
}

/** Options shared by the routing functions, with their defaults. */
export interface RoutingOptions {
  /**
   * `"WALK"` (default), `"BICYCLE"` or `"CAR"` alone, or public transport:
   * `"TRANSIT"` (every transit mode) or any of `"TRAM"`, `"SUBWAY"`,
   * `"RAIL"`, `"BUS"`, `"FERRY"`, `"CABLE_CAR"`, `"GONDOLA"`,
   * `"FUNICULAR"`, with at most one street mode to reach it (walking by
   * default; by bicycle or car, the trip goes on on foot from where the
   * vehicle is left). Case does not matter.
   */
  mode?: string | string[];
  /** `"WALK"` (default), `"BICYCLE"` or `"CAR"`: from public transport to the destinations. */
  modeEgress?: string;
  /**
   * Minutes of walking, to or from public transport, or alone; `Infinity`
   * (default) means the trip limit. Where public transport is allowed and a
   * trip rides none, this limit and the two below leave out the walks
   * between the points and the streets and the last stretch of street, so
   * that the trip may take longer than them, and never longer than
   * `maxTripDuration`.
   */
  maxWalkTime?: number;
  /** Minutes by bicycle, to or from public transport, or alone; `Infinity` (default) means the trip limit. */
  maxBikeTime?: number;
  /**
   * Minutes by car, to or from public transport, or alone; `Infinity` (default) means the trip limit.
   * When a trip may use public transport, the way between a point and its
   * street, and the last stretch along that street, can come on top of this
   * limit and of the two before it: a leg to or from a point far from any
   * street may take longer.
   */
  maxCarTime?: number;
  /** The longest trip, in whole minutes (default 120). */
  maxTripDuration?: number;
  /** Walking speed, km/h (default 3.6). */
  walkSpeed?: number;
  /** Cycling speed, km/h (default 12). */
  bikeSpeed?: number;
  /** Most public transport vehicles boarded in a trip (default 3). */
  maxRides?: number;
  /**
   * Highest level of traffic stress a cyclist rides on, 1 to 4 (default 2),
   * the parts of the streets at the origin and the destination included (a
   * part above it is walked).
   */
  maxLts?: number;
  /**
   * A scenario of car speeds (default null): a table (an object of columns
   * or an array of rows) with `osm_id`, `max_speed` and `speed_type`
   * (`"scale"`, a factor for the car speed of the way's edges, or
   * `"km/h"`, a speed; 0 closes the way to cars), or a GeoJSON
   * FeatureCollection of Polygons or MultiPolygons with properties
   * `poly_id` (string), `scale` and `priority` (integer): each edge takes
   * the factor of the polygon it meets with the highest priority (on a
   * tie, the one it overlaps most). Speeds are kept as 16-bit cm/s: one
   * that would come to 0 or less, or pass that range, is an error.
   */
  newCarspeeds?: ScenarioTable | GeoJsonFeatureCollection | null;
  /** The factor for the car speeds of the edges `newCarspeeds` leaves out, at least 0 (default 1). */
  carspeedScale?: number;
  /**
   * A scenario of levels of traffic stress (default null): a table with
   * `osm_id` and `lts` (integer, 1 to 4), or a GeoJSON FeatureCollection
   * of LineStrings with properties `line_id`, `lts` (1 to 4) and
   * `priority` (not used): each edge takes the level of the closest line
   * among those whose bounding box meets its own. A scenario changes the
   * street search from the origins but not the egress from the stops; on
   * a network with elevation, a call with a scenario routes without slope
   * costs, with a warning.
   */
  newLts?: ScenarioTable | GeoJsonFeatureCollection | null;
  /** Monte Carlo draws per departure minute for frequency-based GTFS (default 5). */
  drawsPerMinute?: number;
  /**
   * Seed of the Monte Carlo draws, an integer. With frequency-based GTFS
   * the results are reproducible only with a seed; without one (null, the
   * default) a random seed is drawn for each call.
   */
  seed?: number | null;
  /**
   * Workers of the network this call uses: a whole number >= 1, or null or
   * Infinity (default) for all of them. More than the network has means
   * all it has; a network without workers routes on the calling thread
   * whatever this is. The origins are shared out in contiguous blocks, one
   * per worker; the results do not depend on how.
   */
  nThreads?: number | null;
  /**
   * Stops the call, which then rejects with the signal's reason (an
   * `AbortError` `DOMException` for `controller.abort()`). On a network
   * with workers, the call's workers are stopped at once and replaced, in
   * the background, by new ones built from the same input; the network
   * stays usable (later calls wait for the new workers). On the calling
   * thread a running call cannot be interrupted: the signal is checked only
   * before it starts.
   */
  signal?: AbortSignal | null;
  /** Must be a boolean (default false); nothing is printed. */
  verbose?: boolean;
  /** Must be a boolean (default true); no progress is shown. */
  progress?: boolean;
  /** Writing the results to files: must be null (default); anything else throws `UnsupportedError`. */
  outputDir?: string | null;
  /** Receives the warnings of the call; by default `console.warn`. */
  onWarning?: WarningHandler;
}

/** Options of `travelTimeMatrix()`. */
export interface TravelTimeMatrixOptions extends RoutingOptions {
  /** Required with public transport; the current time otherwise (default null). */
  departureDatetime?: DateTime | null;
  /** Minutes of departure times, from `departureDatetime` on (default 10). */
  timeWindow?: number;
  /** 1 to 5 distinct whole numbers from 1 to 99 (default 50): the percentiles of the travel times over the window. */
  percentiles?: number | number[];
  /**
   * A fare structure (see `setupFareStructure()`), or null (default): no
   * fares. With one, public transport is routed with the multi-criteria
   * router (McRAPTOR) over `timeWindow * drawsPerMinute` sampled
   * departure times. A trip given by frequencies (GTFS `frequencies.txt`)
   * is then boarded at its first vehicle after the traveller is ready, in
   * whichever of its periods that vehicle runs, as without fares.
   */
  fareStructure?: FareStructure | null;
  /** The highest fare of a trip (default Infinity); a finite value needs a `fareStructure`. */
  maxFare?: number;
}

/**
 * Columns of a travel-time matrix: one row per origin and destination
 * reached, origin-major in input order. `travel_time_pXX` (one per
 * percentile, ascending, two digits: `travel_time_p05`) holds whole
 * minutes, `NA_INT32` where a percentile is not reached.
 */
export interface TravelTimeMatrix {
  from_id: (string | null)[];
  to_id: (string | null)[];
  [travelTime: `travel_time_p${string}`]: Int32Array;
}

/**
 * Travel times between every origin and every destination: on the streets
 * by one mode, or by public transport with the percentiles of the travel
 * times over the departure window (and, for frequency-based trips, over the
 * Monte Carlo draws). Every option is in `TravelTimeMatrixOptions` and
 * `RoutingOptions`. Pairs not reached within `maxTripDuration` are left
 * out.
 *
 * ```js
 * const ttm = await peabiru.travelTimeMatrix(network, points, points, {
 *   mode: ["WALK", "TRANSIT"],
 *   departureDatetime: "2019-05-13 14:00:00",
 *   percentiles: [25, 50, 75],
 *   seed: 42,
 * });
 * console.log(ttm.from_id[1], ttm.to_id[1], ttm.travel_time_p50[1]);
 * ```
 */
export declare function travelTimeMatrix(
  network: Network,
  origins: Points,
  destinations: Points,
  options?: TravelTimeMatrixOptions,
): Promise<TravelTimeMatrix>;

/** Options of `accessibility()`. */
export interface AccessibilityOptions extends TravelTimeMatrixOptions {
  /** Opportunity columns of the destinations (default `"opportunities"`). Missing values count as 0, with a warning. */
  opportunitiesColnames?: string | string[];
  /** `"step"` (default), `"exponential"`, `"fixed_exponential"`, `"linear"` or `"logistic"`. */
  decayFunction?: "step" | "exponential" | "fixed_exponential" | "linear" | "logistic";
  /**
   * 1 to 12 distinct whole minutes from 1 to 120: the cutoffs of
   * `"step"`, and for the other functions the travel time at which the
   * weight is one half; null (default) only with `"fixed_exponential"`,
   * which takes none.
   */
  cutoffs?: number | number[] | null;
  /**
   * The decay constant (`"fixed_exponential"`, between 0 and 1), the width
   * in whole minutes (`"linear"`, 1 to 59) or the standard deviation in
   * minutes (`"logistic"`, at least 1); null (default) otherwise.
   */
  decayValue?: number | null;
}

/**
 * Columns of an accessibility table: one row per origin, opportunity,
 * percentile and cutoff, in that order. No `cutoff` with
 * `"fixed_exponential"`.
 */
export interface AccessibilityTable {
  id: (string | null)[];
  opportunity: string[];
  percentile: Int32Array;
  cutoff?: Int32Array;
  accessibility: Float64Array;
}

/**
 * Access to opportunities from each origin: the opportunities of the
 * destinations (the columns `opportunitiesColnames`), weighted by a decay
 * function of the travel time to them and summed. Every option is in
 * `AccessibilityOptions`, `TravelTimeMatrixOptions` and `RoutingOptions`.
 *
 * ```js
 * const access = await peabiru.accessibility(network, points, points, {
 *   opportunitiesColnames: "jobs",
 *   mode: "WALK",
 *   cutoffs: [10, 20],
 * });
 * console.log(access.id, access.cutoff, access.accessibility);
 * ```
 */
export declare function accessibility(
  network: Network,
  origins: Points,
  destinations: Points,
  options?: AccessibilityOptions,
): Promise<AccessibilityTable>;

/** Options of `expandedTravelTimeMatrix()`. */
export interface ExpandedTravelTimeMatrixOptions extends RoutingOptions {
  /** Required: the first departure time. */
  departureDatetime?: DateTime | null;
  /** Minutes of departure times, from `departureDatetime` on (default 10). */
  timeWindow?: number;
  /** Break each trip down into its parts (default false). */
  breakdown?: boolean;
}

/** Options of `arrivalTravelTimeMatrix()`. */
export interface ArrivalTravelTimeMatrixOptions extends RoutingOptions {
  /** Required: the time by which trips must arrive. */
  arrivalDatetime: DateTime;
  /** Break each trip down into its parts (default false). */
  breakdown?: boolean;
}

/**
 * Columns of an expanded or arrival matrix: times are minutes with one
 * decimal, `NaN` for trips longer than `maxTripDuration` (whose `routes`
 * are null and `n_rides` `NA_INT32`). `departure_time` is `"HH:MM:SS"`
 * (hours not wrapped at 24); `draw_number` counts the draws of a departure
 * minute from 1; `routes` holds the route ids of the rides joined by
 * `"|"`, or `"[WALK]"` for a trip on foot. The breakdown columns are
 * present only with `breakdown: true`.
 */
export interface ExpandedMatrix {
  from_id: (string | null)[];
  to_id: (string | null)[];
  departure_time: string[];
  draw_number: Int32Array;
  access_time?: Float64Array;
  wait_time?: Float64Array;
  ride_time?: Float64Array;
  transfer_time?: Float64Array;
  egress_time?: Float64Array;
  routes: (string | null)[];
  n_rides?: Int32Array;
  total_time: Float64Array;
}

/**
 * Travel times by public transport minute by minute: one row per origin,
 * destination, departure minute of the window and Monte Carlo draw,
 * instead of percentiles, with the routes taken and, with `breakdown`, the
 * parts of each trip. Every option is in `ExpandedTravelTimeMatrixOptions`
 * and `RoutingOptions`. A street mode alone throws `UnsupportedError` (use
 * `travelTimeMatrix()`).
 *
 * ```js
 * const etm = await peabiru.expandedTravelTimeMatrix(network, points, points, {
 *   mode: ["WALK", "TRANSIT"],
 *   departureDatetime: "2019-05-13 14:00:00",
 *   timeWindow: 2,
 *   seed: 42,
 *   breakdown: true,
 * });
 * console.log(etm.departure_time[0], etm.routes[0], etm.total_time[0]);
 * ```
 *
 * Throws with a street mode alone.
 */
export declare function expandedTravelTimeMatrix(
  network: Network,
  origins: Points,
  destinations: Points,
  options?: ExpandedTravelTimeMatrixOptions,
): Promise<ExpandedMatrix>;

/**
 * The latest trip by public transport that arrives by `arrivalDatetime`,
 * for each origin and destination: the departures of the
 * `maxTripDuration` minutes before it are searched, and each pair keeps the
 * one that leaves last and arrives in time. The columns are those of
 * `expandedTravelTimeMatrix()`. Every option is in
 * `ArrivalTravelTimeMatrixOptions` and `RoutingOptions`. A street mode
 * alone throws `UnsupportedError`.
 *
 * ```js
 * const atm = await peabiru.arrivalTravelTimeMatrix(network, points, points, {
 *   mode: ["WALK", "TRANSIT"],
 *   arrivalDatetime: "2019-05-13 15:00:00",
 *   seed: 42,
 * });
 * console.log(atm.from_id[0], atm.to_id[0], atm.departure_time[0], atm.total_time[0]);
 * ```
 *
 * Throws with a street mode alone.
 */
export declare function arrivalTravelTimeMatrix(
  network: Network,
  origins: Points,
  destinations: Points,
  options: ArrivalTravelTimeMatrixOptions,
): Promise<ExpandedMatrix>;

/** Options of `detailedItineraries()`. */
export interface DetailedItinerariesOptions extends Omit<RoutingOptions, "drawsPerMinute" | "seed"> {
  /** Required with public transport; the current time otherwise. */
  departureDatetime?: DateTime | null;
  /** Minutes of departure times, from `departureDatetime` on (default 10). */
  timeWindow?: number;
  /**
   * With `shortestPath: false`, how many minutes after the best arrival at
   * a stop the multi-criteria search still keeps a state there, which
   * widens the set of alternatives (default 0). Must be 0 with
   * `shortestPath: true`, with a `fareStructure`, and with public
   * transport on a network with frequency-based trips.
   */
  suboptimalMinutes?: number;
  /** Only the fastest itinerary of each pair (default true); `false` gives the alternatives, one per sequence of routes. */
  shortestPath?: boolean;
  /** Route from every origin to every destination (default false: pair them row by row, a single origin or destination repeated to match the other). */
  allToAll?: boolean;
  /** A fare structure (default null): trips routed with fares, and fare columns in the result. */
  fareStructure?: FareStructure | null;
  /** The highest fare of a trip (default Infinity); a finite value needs a `fareStructure`. */
  maxFare?: number;
  /** Plain rows instead of GeoJSON features (default false). */
  dropGeometry?: boolean;
  /**
   * Add the properties `osm_id_list`, `edge_id_list`, `board_stop_id` and
   * `alight_stop_id` to each row (default false; needs
   * `dropGeometry: false`): see `ItineraryRow`.
   */
  osmLinkIds?: boolean;
  /**
   * Add to each row, after `route`, what its ride was made on (default
   * false): `trip_id`, `pattern`, `direction_id`, `board_stop_id`,
   * `alight_stop_id`, `board_stop_sequence` and `alight_stop_sequence`, all
   * null on street legs. It needs no geometry. The rows then join to the
   * tables of `transitPatterns()`, which gives the stops a ride passes and
   * the time at each:
   *
   * ```js
   * const legs = await peabiru.detailedItineraries(network, origins, destinations, {
   *   mode: ["WALK", "TRANSIT"], departureDatetime, rideDetails: true, dropGeometry: true,
   * });
   * const tables = await peabiru.transitPatterns(network, { stopTimes: true });
   * const ride = legs.find((leg) => leg.pattern !== null);
   * // the stops of the ride, boarding and alighting stops included
   * const stops = tables.pattern_stops.filter((s) => s.pattern === ride.pattern &&
   *   s.stop_sequence >= ride.board_stop_sequence && s.stop_sequence <= ride.alight_stop_sequence);
   * // and when the vehicle is at each (seconds after midnight)
   * const times = tables.stop_times.filter((s) => s.pattern === ride.pattern && s.trip_id === ride.trip_id &&
   *   s.stop_sequence >= ride.board_stop_sequence && s.stop_sequence <= ride.alight_stop_sequence);
   * ```
   */
  rideDetails?: boolean;
  /**
   * What the trips by car keep off (default null: nothing): any of `"toll"`,
   * `"ferry"` and `"unpaved"`. It needs `mode: "CAR"`, without public
   * transport, and a network built with `roadFeatures: true`; anything else is
   * an error. `drivingDirections()` says what it means exactly.
   */
  avoid?: RoadFeature | RoadFeature[] | null;
}

/**
 * What a ride was made on (`rideDetails`); every property is null on a
 * street leg.
 */
export interface RideDetails {
  /** The GTFS trip of the vehicle (`trip_id` of `transitPatterns()`). */
  trip_id?: string | null;
  /** The trip pattern of the ride, as `transitPatterns()` numbers them (from 0). */
  pattern?: number | null;
  /** The GTFS `direction_id` of the trip, 0 or 1; null when it has none. */
  direction_id?: number | null;
  /** The position of the boarding stop in the pattern, from 1 (`stop_sequence` of `transitPatterns()`). */
  board_stop_sequence?: number | null;
  /** The position of the alighting stop in the pattern, from 1. */
  alight_stop_sequence?: number | null;
}

/**
 * One leg of an itinerary: durations and waits are minutes with one
 * decimal, distances metres; `route` is the GTFS `route_id` of a ride,
 * empty for a street leg.
 */
export interface ItineraryRow extends RideDetails, RoadFeatureMetres {
  from_id: string | null;
  from_lat: number;
  from_lon: number;
  to_id: string | null;
  to_lat: number;
  to_lon: number;
  /** The itinerary of the pair, from 1. */
  option: number;
  /** `"HH:MM:SS"`, when the itinerary leaves the origin. */
  departure_time: string;
  total_duration: number;
  total_distance: number;
  /** With a fare structure only. */
  total_fare?: number;
  /** The leg, from 1. */
  segment: number;
  /** `"WALK"`, `"BICYCLE"`, `"CAR"`, or the mode of a ride, such as `"BUS"`. */
  mode: string;
  /** With a fare structure only: the fare paid up to the end of the leg. */
  cumulative_fare?: number;
  segment_duration: number;
  wait: number;
  /**
   * Only when public transport was routed on a network with
   * frequency-based trips: `true` for a ride boarded at its expected time
   * (its `wait` is the expected one, a minute to board plus half the
   * headway, and its start is not a timetabled departure), `false` for
   * every other leg.
   */
  expected_wait?: boolean;
  distance: number;
  route: string;
  /**
   * With `osmLinkIds`: the OpenStreetMap way ids of a street leg's edges,
   * as `"[id1, id2, ...]"` (`"[]"` for a ride; consecutive edges on a
   * roundabout give only their first ids, connectors none).
   */
  osm_id_list?: string;
  /** With `osmLinkIds`: the indices of those edges in the street network (`edge_index` of `streetNetworkToSf()`), as `"[i1, i2, ...]"`; `streetEdges()` gives their names. */
  edge_id_list?: string;
  /**
   * With `osmLinkIds` or `rideDetails`: a ride's boarding stop,
   * `"<feed>:<stop_id>"`, as in `transitNetworkToSf()` and
   * `transitPatterns()`; on street legs empty with `osmLinkIds` alone, null
   * with `rideDetails`.
   */
  board_stop_id?: string | null;
  /** With `osmLinkIds` or `rideDetails`: a ride's alighting stop, as `board_stop_id`. */
  alight_stop_id?: string | null;
}

/** A leg with its line (longitude, latitude), as a GeoJSON feature. */
export interface ItineraryFeature {
  type: "Feature";
  properties: ItineraryRow;
  geometry: { type: "LineString"; coordinates: [number, number][] };
}

/**
 * The legs of the trips between pairs of origins and destinations: each
 * walk, ride by bicycle or car and public transport ride, with its
 * duration, wait, distance, route and line. Each pair gets its fastest
 * itinerary over the departure window (the trip by the street mode alone,
 * or by public transport, whichever is faster) or, with
 * `shortestPath: false`, the alternatives found by the multi-criteria
 * router (McRAPTOR). One row per leg, as a GeoJSON `FeatureCollection` or,
 * with `dropGeometry`, an array of rows; pairs without an itinerary have
 * none. Every option is in `DetailedItinerariesOptions` and
 * `RoutingOptions`.
 *
 * A point away from the streets is reached on foot (at `walkSpeed`,
 * whatever the mode) from where it meets the nearest street, at both ends
 * of a trip: the duration and distance of the trip by the street mode
 * alone count the walk from the origin to the street and from the street
 * to the destination, so that on foot it takes the time of
 * `travelTimeMatrix()` (which gives whole minutes, rounded down); a public
 * transport trip counts them in its first and last legs. The lines run
 * along the streets. By car, the trip by the street mode alone takes the
 * fastest route: the time of `travelTimeMatrix()` but for the turn from the
 * last street onto the destination's street segment, which the itinerary
 * counts and the matrix does not (up to 1.5 minutes).
 * Between two points on the same street segment the trip by the street mode
 * goes straight along the segment when the mode may travel it in that
 * direction and that is faster than going to an end of the segment and back
 * (a bicycle is walked along a segment it may not ride), as the matrices do;
 * its line is then the piece of the segment between the two points.
 *
 * On a network whose GTFS has frequency-based trips (`frequencies.txt`),
 * public transport is routed by the search of `tripOptions()`, with
 * expected waits and no random draws: a vehicle of such a trip is boarded
 * a minute (the minimum time to board, as for any ride) plus half the
 * headway after the traveller reaches the stop, within the period; where
 * `exact_times` is 1, at its scheduled departures. The itinerary is then
 * the fastest option of `tripOptions()` on total time or, with
 * `shortestPath: false`, the trip by the street mode alone and the
 * fastest trip of each departure minute, one per sequence of routes
 * (`suboptimalMinutes` must be 0). The rows have
 * one more property, `expected_wait`, after `wait`, the result is the
 * same on every call, and a warning (`onWarning`) says once per call that
 * the waits are expected ones.
 *
 * With `modeEgress:
 * "CAR"`, a pair whose egress crosses a turn restriction with two or more
 * via ways, which can be read in either order, always gets the itinerary
 * of a freshly built network routing that pair alone, with a warning.
 *
 * ```js
 * const back = { id: [...points.id].reverse(), lon: [...points.lon].reverse(), lat: [...points.lat].reverse() };
 * const legs = await peabiru.detailedItineraries(network, points, back, {
 *   mode: "BICYCLE",
 *   departureDatetime: "2019-05-13 14:00:00",
 *   dropGeometry: true,
 * });
 * console.log(legs.map((r) => `${r.from_id} > ${r.to_id}: ${r.total_duration} min, ${r.total_distance} m`));
 * ```
 */
export declare function detailedItineraries(
  network: Network,
  origins: Points,
  destinations: Points,
  options?: DetailedItinerariesOptions,
): Promise<{ type: "FeatureCollection"; features: ItineraryFeature[] } | ItineraryRow[]>;

/** Options of `drivingDirections()`. */
export interface DrivingDirectionsOptions {
  /** The current time by default. The times of a car do not depend on it: it is checked and changes nothing else. */
  departureDatetime?: DateTime | null;
  /** Longest drive in minutes; `Infinity` (default) means the trip limit. */
  maxCarTime?: number;
  /** The longest trip, in whole minutes driven (default 120): a limit for the sum of the `duration` of a pair. */
  maxTripDuration?: number;
  /** Walking speed between the points and the streets, km/h (default 3.6). That way counts for no `distance`, no `duration` and no limit: the speed changes neither the pairs that have a trip nor the seconds of one. (Of ways that take the same seconds, a network with `carHierarchy` may give another.) */
  walkSpeed?: number;
  /** Route from every origin to every destination (default false: pair them row by row, a single origin or destination repeated to match the other). */
  allToAll?: boolean;
  /** A scenario of car speeds (default null), as in `RoutingOptions`. */
  newCarspeeds?: ScenarioTable | GeoJsonFeatureCollection | null;
  /** The factor for the car speeds of the edges `newCarspeeds` leaves out, at least 0 (default 1). */
  carspeedScale?: number;
  /** Plain rows instead of GeoJSON features (default false). It must be false with `format: "osrm"`, which needs the lines. */
  dropGeometry?: boolean;
  /** `"table"` (default): one row per maneuver. `"osrm"`: one object per pair, with a route answer of OSRM. */
  format?: "table" | "osrm";
  /**
   * With `format: "osrm"` only: how the lines are written, encoded with 6
   * decimal places (`"polyline6"`, used when it is not given) or 5
   * (`"polyline"`), or as GeoJSON.
   */
  geometry?: "polyline6" | "polyline" | "geojson" | null;
  /**
   * With `format: "osrm"` only: the side of the road the steps report,
   * `"right"` when it is not given. It changes no maneuver.
   */
  drivingSide?: "right" | "left" | null;
  /**
   * What the trips keep off (default null: nothing): any of `"toll"`,
   * `"ferry"` and `"unpaved"`. It needs a network built with
   * `roadFeatures: true`; any other is an error.
   */
  avoid?: RoadFeature | RoadFeature[] | null;
  /** Workers of the network this call uses, as in `RoutingOptions`. */
  nThreads?: number | null;
  /** Stops the call, as in `RoutingOptions`. */
  signal?: AbortSignal | null;
  /** Receives the warnings; by default `console.warn`. */
  onWarning?: WarningHandler;
  /** Must be a boolean; nothing is printed. */
  verbose?: boolean;
  /** Must be a boolean; nothing is printed. */
  progress?: boolean;
}

/** One maneuver of a car trip, from `drivingDirections()`. */
export interface ManeuverRow extends RoadFeatureMetres {
  from_id: string | null;
  to_id: string | null;
  /** The number of the maneuver in its pair, from 1. */
  step: number;
  /**
   * What happens: `"depart"`, `"turn"`, `"continue"` (a turn that stays on
   * the same street), `"new name"`, `"merge"`, `"on ramp"`, `"off ramp"`,
   * `"fork"`, `"end of road"`, `"roundabout"`, `"exit roundabout"` or
   * `"arrive"`.
   */
  type: string;
  /**
   * Which way: `"straight"`, `"slight right"`, `"right"`, `"sharp right"`,
   * `"uturn"`, `"sharp left"`, `"left"` or `"slight left"`; null at the two
   * ends.
   */
  modifier: string | null;
  /** Of a `"roundabout"`, the number of the exit taken, not counting the service ways passed; null for any other maneuver, and for a trip that ends on the ring. */
  exit: number | null;
  /** The name of the street after the maneuver (for a roundabout, of the street taken out of it); null without one. */
  name: string | null;
  /** The number of that street (`"BR-101"`). */
  ref: string | null;
  /** Where it leads, as signposted. */
  destination: string | null;
  /** The numbers of the roads it leads to. */
  destination_ref: string | null;
  /** The number of the exit. */
  junction_ref: string | null;
  /** Metres driven from this maneuver to the next, 0 for the last. */
  distance: number;
  /** Seconds driven from this maneuver to the next, 0 for the last. */
  duration: number;
  /** The bearing the junction is reached by, degrees from north (0 to 359); null before the first maneuver. */
  bearing_before: number | null;
  /** The bearing it is left by; null after the last maneuver. */
  bearing_after: number | null;
  /** Where it happens. */
  lon: number;
  lat: number;
}

/** A maneuver with the line driven from it to the next (longitude, latitude), as a GeoJSON feature; the line of the last is its place twice. */
export interface ManeuverFeature {
  type: "Feature";
  properties: ManeuverRow;
  geometry: { type: "LineString"; coordinates: [number, number][] };
}

/** A pair with its answer, from `drivingDirections()` with `format: "osrm"`. */
export interface OsrmPair {
  from_id: string | null;
  to_id: string | null;
  /** The answer as an object (`JSON.stringify()` gives the text the R and Python packages return). */
  osrm: OsrmAnswer;
}

/** A route answer in the format of OSRM: with `code: "Ok"`, two `waypoints` and one route; with `code: "NoRoute"`, a `message` alone. */
export interface OsrmAnswer {
  code: "Ok" | "NoRoute";
  message?: string;
  waypoints?: { name: string; location: [number, number] }[];
  routes?: OsrmRoute[];
}

/** The route of an `OsrmAnswer`, with one leg whose steps are the maneuvers. */
export interface OsrmRoute {
  /** Metres driven. */
  distance: number;
  /** Seconds driven. */
  duration: number;
  /** The seconds again. */
  weight: number;
  weight_name: "duration";
  /** A string (`"polyline6"`, `"polyline"`) or a GeoJSON LineString, by the option `geometry`. */
  geometry: string | { type: "LineString"; coordinates: [number, number][] };
  /** `summary` has the two streets with the most metres. */
  legs: { distance: number; duration: number; weight: number; summary: string; steps: OsrmStep[] }[];
}

/** A step of an `OsrmRoute`: one maneuver, and the street to the next. */
export interface OsrmStep {
  distance: number;
  duration: number;
  weight: number;
  geometry: string | { type: "LineString"; coordinates: [number, number][] };
  /** Empty for a street without a name. */
  name: string;
  /** Only when the street has them, as `destinations` (`"numbers: places"`) and `exits`. */
  ref?: string;
  destinations?: string;
  exits?: string;
  mode: "driving";
  driving_side: "right" | "left";
  /** `exit` is on both steps of a roundabout. */
  maneuver: {
    location: [number, number];
    bearing_before: number;
    bearing_after: number;
    type: string;
    modifier?: string;
    exit?: number;
  };
  /**
   * The junction of the maneuver alone, not those driven past. On a network
   * built with `roadFeatures: true`, `classes` has those of `"toll"`, `"ferry"`
   * and `"unpaved"` that the step has, when it has any.
   */
  intersections: { location: [number, number]; bearings: number[]; entry: boolean[]; in?: number; out?: number; classes?: RoadFeature[] }[];
}

/**
 * What a driver is told along the fastest car trip of each pair: one row
 * per maneuver (depart, turn, take a ramp, leave a roundabout by its second
 * exit, arrive), with the street that follows, the metres and seconds to
 * the next maneuver, and the line between the two. The rows are a GeoJSON
 * `FeatureCollection` or, with `dropGeometry`, an array; pairs without a
 * car trip have none. The network must be built with `streetNames: true`;
 * any other is an error. Every option is in `DrivingDirectionsOptions`.
 *
 * The way is the fastest one. Each point meets the nearest street that a car
 * may use, one-way streets included but not motorways, tunnels and covered
 * ways, and the car leaves a one-way street, or arrives by it, in its
 * direction. An origin whose nearest place on a street is a junction is at the
 * junction: the car leaves by any of the streets there, whichever serves the
 * trip best. When no trip gets to the one-way street of a destination within
 * the time limits, the destination meets the nearest street with two ways
 * instead. `detailedItineraries()` and the travel time matrices leave the
 * one-way streets out: their points meet the nearest street with two ways.
 * Where both points of a pair meet the same streets by either rule, and the
 * origin is not at a junction, the way is that of `detailedItineraries()` with
 * `mode: "CAR"` and the same options; near one-way streets the two trips can
 * start and end on other streets and take other times, and from a junction the
 * itinerary, which leaves it along the street that the point meets, can take
 * longer.
 *
 * The distances, the durations and the lines are of what is driven: the
 * metres and the seconds along the streets, from the place where the origin
 * meets its street to the one where the destination meets its own. The way
 * between each point and its street is in none of them, so that from a point
 * to itself there are 0 m and 0 s. `detailedItineraries()` and
 * `travelTimeMatrix()` do count it, on foot at their `walkSpeed`, so their
 * times are longer for points away from a street. An itinerary also has its
 * metres in the distance, and the whole of its first and last street segments
 * in its distance and line.
 *
 * The limits `maxTripDuration` and `maxCarTime` are of the time driven too: a
 * pair has rows when their durations add up to the limit or less. In
 * `detailedItineraries()` and the travel time matrices the same options are of
 * the time from point to point, the way to the streets included, so a pair may
 * have directions and no itinerary within the same limit.
 *
 * A junction gets a maneuver when there is something to say: not at a bend
 * where no other street meets, nor where the way goes on as anyone would
 * expect, as along a road that a ramp leaves. Where other streets meet and a
 * car may take none of them, only a turn of more than 40 degrees is told.
 * The ramps are those of motorways and trunk roads (`motorway_link`,
 * `trunk_link`); the links of lesser roads are streets like others.
 * Junctions a few metres apart that a driver takes for one (a slip lane, the
 * two carriageways of a divided road, two side streets not quite in front of
 * each other) get one maneuver or none. A street that changes name with no
 * turn is told when the new one is followed for 200 m or more, and not when
 * the road keeps its number. Nothing is told at a junction less than 1 m
 * from where the drive starts or ends.
 *
 * No text is given: `type` and `modifier` are words of a fixed list, those
 * of the route steps of OSRM, to write the instructions from, in any
 * language.
 *
 * On a network built with `roadFeatures: true`, `avoid` keeps the trips off any
 * of `"toll"`, `"ferry"` and `"unpaved"`. It is a ban, however much longer the
 * way is, with three exceptions. The streets that the two points are on may
 * have any of them (an origin at a junction starts along one to avoid only
 * when no other way leads from there to the rest of the streets). A point may
 * have nothing else around it, as a farm on an unpaved road has: the car then
 * takes the fastest way out to the rest of the streets, and the ban holds from
 * there on; the same goes, backwards, for a destination, and those ways take
 * no ferry that is to be avoided. And when there is still no trip within the
 * time limits, as few of them as possible are given up, tolls before ferries
 * and ferries before unpaved streets: `not_avoided` says which.
 * A destination on a one-way street meets the nearest street with two ways
 * instead only when no trip gets to its own within the time limits, whatever is
 * given up: a trip to its street that has to break the ban is given first.
 *
 * `toll_distance`, `ferry_distance` and `unpaved_distance` have the metres
 * driven on each, those of the exceptions too.
 *
 * ```js
 * const named = await peabiru.buildNetwork({ pbf, streetNames: true });
 * const point = (i) => ({ id: [points.id[i]], lon: [points.lon[i]], lat: [points.lat[i]] });
 * const steps = await peabiru.drivingDirections(named, point(0), point(20), { dropGeometry: true });
 * for (const s of steps) console.log(s.type, s.modifier ?? "", s.name ?? "(no name)", `${s.distance} m`);
 * named.free();
 * ```
 *
 * With `format: "osrm"` the result is an array with one `OsrmPair` per pair,
 * those without a trip included: a route answer of OSRM whose steps are the
 * maneuvers, for the programs that read those. It comes parsed, as an
 * object, where the R and Python packages give the JSON text. A pair without
 * a trip has the code `"NoRoute"`, whatever the reason: no way for a car, a
 * point far from any street, or a trip over the time limit. There is no
 * `distance` nor `hint` in the waypoints, and no voice or banner
 * instructions, annotations or lanes; a bearing there is not (before
 * `depart`, after `arrive`) is 0.
 *
 * The steps are not always those OSRM would give for the same way: every
 * road that ends at another, to both sides, is an `end of road`; a
 * `new name` is told only when both the name and the number change and the
 * street is followed for 200 m; `rotary` and `roundabout turn` are not used;
 * two turns to opposite sides less than 30 m apart that go straight on are
 * one junction; the bearing of a ring is that at its junction; and every way
 * out of a ring open to cars counts for `exit`, but for the service ways
 * passed (`highway=service`: driveways, car parks).
 */
export declare function drivingDirections(
  network: Network,
  origins: Points,
  destinations: Points,
  options?: DrivingDirectionsOptions,
): Promise<{ type: "FeatureCollection"; features: ManeuverFeature[] } | ManeuverRow[] | OsrmPair[]>;

/**
 * The traces of `matchTrace()`, one or more:
 *
 * - points: an array of `{lon, lat}` objects or an object of columns `lon`,
 *   `lat` (WGS 84), with `trace_id` for more than one trace. The order of the
 *   rows is the order the points were passed by, and traces come in the
 *   order they first appear. Without `trace_id` all are one trace, `"1"`. An
 *   id is text or a number: a missing one (`null`, `NaN` or blank) is an
 *   error, and so is a number of 2^53 or more, which may not be the one that
 *   was written (a `bigint` is exact);
 * - a GeoJSON object with lines (a `FeatureCollection`, a `Feature`, a
 *   `LineString`, a `MultiLineString` or a `GeometryCollection`), each line a
 *   trace, in WGS 84 (a `crs` is not read: give the file for that). The id of a feature is the first it has of `trace_id` and `id` in
 *   its properties, its own `id`, and `name`, when no other feature has it,
 *   and else its number, from 1; the second line of the same feature has
 *   `/2` after it;
 * - a `.gpx`, `.kml`, `.geojson` or `.json` file, `{ name, data }`, as
 *   `readTrace()` reads it. Of a `.csv` file, give the rows.
 */
export type Traces =
  | { trace_id?: string | number | bigint; lon: number; lat: number }[]
  | { trace_id?: ArrayLike<string | number | bigint>; lon: ArrayLike<number>; lat: ArrayLike<number> }
  | { type: string; features?: unknown[]; geometry?: unknown; coordinates?: unknown; [key: string]: unknown }
  | { name: string; data: Uint8Array | ArrayBuffer | ArrayBufferView | string };

/** Options of `matchTrace()`. */
export interface MatchTraceOptions {
  /** What went along the traces: only `"CAR"` (default) is supported; any other is an `UnsupportedError`. */
  mode?: string;
  /** Metres between a point and the streets it may be on, at most (default 50): more than 0, up to 1000. Keep it at four times `gpsAccuracy` or more. */
  radius?: number;
  /** How far the points are from where the car was, metres (their standard deviation; default 10): from 0.01 to 1000. */
  gpsAccuracy?: number;
  /** What to return: `"route"` (default), one row per stretch; `"points"`, one per point; `"directions"`, one per maneuver, for which the network needs `streetNames: true`. */
  output?: "route" | "points" | "directions";
  /** Plain rows instead of GeoJSON features (default false). It must be false with `format: "osrm"`, which needs the lines; the points are plain rows either way. */
  dropGeometry?: boolean;
  /** `"table"` (default) or, with `output: "directions"` only, `"osrm"`: one object per trace, with a match answer of OSRM. */
  format?: "table" | "osrm";
  /** With `format: "osrm"` only, as in `DrivingDirectionsOptions`. */
  geometry?: "polyline6" | "polyline" | "geojson" | null;
  /** With `format: "osrm"` only, as in `DrivingDirectionsOptions`. */
  drivingSide?: "right" | "left" | null;
  /** A scenario of car speeds (default null), as in `RoutingOptions`. */
  newCarspeeds?: ScenarioTable | GeoJsonFeatureCollection | null;
  /** The factor for the car speeds of the edges `newCarspeeds` leaves out, at least 0 (default 1). */
  carspeedScale?: number;
  /** Workers of the network this call uses, as in `RoutingOptions`: the traces are divided among them. */
  nThreads?: number | null;
  /** Stops the call, as in `RoutingOptions`. */
  signal?: AbortSignal | null;
  /** Receives the warnings, as that of a trace on no street; by default `console.warn`. */
  onWarning?: WarningHandler;
  /** Must be a boolean; nothing is printed. */
  verbose?: boolean;
  /** Must be a boolean; nothing is printed. */
  progress?: boolean;
}

/** One stretch of a trace, from `matchTrace()` with `output: "route"`. */
export interface MatchedStretchRow {
  trace_id: string;
  /** Its number in the trace, from 1. */
  stretch: number;
  /** Whether it is along the streets; false for a gap. */
  matched: boolean;
  /** The points of the trace at its ends, by their numbers, from 1. A gap runs from the last point of the stretch before it to the first of the one after it. */
  first_point: number;
  last_point: number;
  /** Metres, driven or, for a gap, of its line. */
  distance: number;
  /** Seconds of the drive; null for a gap. */
  duration: number | null;
  /** The street edges driven, in order, a string such as `"[12, 14, 20]"` that `streetEdges()` takes; `"[]"` for a gap. An edge driven twice is there twice. */
  edge_ids: string;
}

/** A stretch with the line driven (longitude, latitude) or, for a gap, that of the trace, as a GeoJSON feature. */
export interface MatchedStretchFeature {
  type: "Feature";
  properties: MatchedStretchRow;
  geometry: { type: "LineString"; coordinates: [number, number][] };
}

/** One point of a trace, from `matchTrace()` with `output: "points"`; what follows `stretch` is null when it is not `matched`. */
export interface MatchedPointRow {
  trace_id: string;
  /** Its number in the trace, from 1. */
  point: number;
  /** As given. */
  lon: number;
  lat: number;
  /** Whether it is on a stretch along the streets. */
  matched: boolean;
  /** The stretch it is on. */
  stretch: number;
  /** The street edge it is on, and the OpenStreetMap way that is part of. */
  edge_id: number | null;
  osm_id: number | null;
  /** Metres along the edge from its start. */
  offset: number | null;
  /** Metres between the point and its place on the street. */
  distance: number | null;
  /** That place. */
  matched_lon: number | null;
  matched_lat: number | null;
}

/** One maneuver along a trace, from `matchTrace()` with `output: "directions"`: the stretch it is of and the properties of a `ManeuverRow` from `step` on. */
export interface MatchedManeuverRow extends Omit<ManeuverRow, "from_id" | "to_id"> {
  trace_id: string;
  stretch: number;
}

/** A maneuver along a trace with the line driven from it to the next, as a GeoJSON feature. */
export interface MatchedManeuverFeature {
  type: "Feature";
  properties: MatchedManeuverRow;
  geometry: { type: "LineString"; coordinates: [number, number][] };
}

/** A trace with its answer, from `matchTrace()` with `format: "osrm"`. */
export interface OsrmTrace {
  trace_id: string;
  /** The answer as an object (`JSON.stringify()` gives the text the R and Python packages return). */
  osrm: OsrmMatchAnswer;
}

/** A match answer in the format of OSRM: with `code: "NoMatch"`, a `message` alone. */
export interface OsrmMatchAnswer {
  code: "Ok" | "NoMatch";
  message?: string;
  /** One per stretch along the streets. */
  matchings?: OsrmRoute[];
  /**
   * One per point, null for those of a gap: the street and the place on it,
   * the metres to it, the number of the matching, from 0, and
   * `waypoint_index`, 0 for the first point of the stretch, 1 for the last
   * and null for those between.
   */
  tracepoints?: ({
    name: string;
    location: [number, number];
    distance: number;
    matchings_index: number;
    waypoint_index: number | null;
  } | null)[];
}

/**
 * Map matching: the streets that lines, or the points of GPS traces, follow
 * by car. The result is the route along the streets with every street edge
 * driven, the place of each point on them, or the directions a driver would
 * have been given. The route and the directions are a GeoJSON
 * `FeatureCollection` or, with `dropGeometry`, an array of rows; the points
 * are always rows. Every option is in `MatchTraceOptions`.
 *
 * Of all the ways to drive by the points of a trace, the most likely is
 * taken, by the hidden Markov model of Newson and Krumm (2009,
 * <https://doi.org/10.1145/1653771.1653818>): a point may be on any street
 * open to cars within `radius` metres, the nearer the likelier, and from one
 * point to the next the car takes the fastest way, with the turn costs and
 * the turn restrictions of the network, the likelier the closer its length
 * is to the straight line between the two. Points may be a few metres or
 * some kilometres apart, but between points far apart the fastest way is all
 * there is to go by.
 *
 * ```js
 * const named = await peabiru.buildNetwork({ pbf, streetNames: true });
 * const ride = [
 *   { lon: -46.6295, lat: -23.5560 }, { lon: -46.6290, lat: -23.5547 }, { lon: -46.6291, lat: -23.5559 },
 *   { lon: -46.6309, lat: -23.5563 }, { lon: -46.6330, lat: -23.5564 },
 * ];
 * const [route] = await peabiru.matchTrace(named, ride, { dropGeometry: true });
 * console.log(route.matched, `${route.distance} m`, `${route.duration} s`);
 * const streets = await peabiru.streetEdges(named, route.edge_ids);
 * console.log(new Set(streets.map((s) => s.name)));
 * named.free();
 * ```
 *
 * The default `gpsAccuracy`, 10, is for the points of a phone. For a line
 * drawn along the streets, such as that of an itinerary, 5 or less also gives
 * back loops and side streets of a few tens of metres, which 10 may take for
 * errors of the points. Points closer to each other than twice this say
 * nothing of where the car goes and are placed on the way found by the others,
 * even where that is farther than `radius` from them. Keep `radius` at four
 * times `gpsAccuracy` or more: with less, points that are on a street are left
 * out and the trace breaks into pieces. For noisy points raise both, as in
 * `{ gpsAccuracy: 20, radius: 100 }`; a larger radius takes longer.
 *
 * A trace comes in stretches: along the streets, or gaps, where it keeps the
 * line it came with. A stretch starts at the place of its first point and ends
 * at that of its last: points that noise puts before the one or after the
 * other are held there, and its distance is the one from place to place. There
 * is a gap at the points with no street near enough, between two points with
 * no way from one to the other, or only one much longer than the straight line
 * (more than 100 m plus five times the larger of it and the usual distance
 * from one point of the trace to the next) or than 200 km, and where the
 * points cross a street without following it. Of the places where the next
 * point may be, those that the car reaches later than the first of them, by
 * more than half its time and 3 minutes, are not taken. A gap is never an
 * error; a trace with no stretch along the streets gives a warning.
 *
 * Times and heights of the points are not read: durations are those of the
 * network. A KMZ file has to be unzipped first. A car that turns round and
 * goes back by less than five times `gpsAccuracy` is taken for an error of
 * the points. Which of two streets drawn one on the other was driven cannot
 * be told.
 *
 * With `format: "osrm"` the result is an array with one `OsrmTrace` per
 * trace: a match answer of OSRM, parsed, whose `matchings` have the
 * maneuvers as steps, as in `drivingDirections()`. There is no `confidence`,
 * `alternatives_count` nor `hint`.
 */
export declare function matchTrace(
  network: Network,
  trace: Traces,
  options?: MatchTraceOptions,
): Promise<
  | { type: "FeatureCollection"; features: MatchedStretchFeature[] | MatchedManeuverFeature[] }
  | MatchedStretchRow[]
  | MatchedPointRow[]
  | MatchedManeuverRow[]
  | OsrmTrace[]
>;

/** One point of a trace, from `readTrace()`. */
export interface TracePoint {
  trace_id: string;
  /** Its number in the trace, from 1. */
  point: number;
  lon: number;
  lat: number;
}

/**
 * The points of the traces of a `.gpx`, `.kml`, `.geojson` or `.json` file,
 * one row per point, in the order of the file: to look at, to filter or to
 * change before `matchTrace()`, which takes them (and `{ name, data }` as
 * well). `name` is the name of the file, whose extension says what it is, and
 * `data` its bytes or its text. It needs the WebAssembly module: `await init()` or
 * `buildNetwork()` first.
 *
 * ```js
 * await peabiru.init();
 * const gpx = `<gpx><trk><name>ride</name><trkseg>
 *   <trkpt lat="-23.5560" lon="-46.6296"/><trkpt lat="-23.5559" lon="-46.6330"/>
 * </trkseg></trk></gpx>`;
 * console.log(peabiru.readTrace("ride.gpx", gpx));
 * ```
 *
 * The traces are, of a `.gpx`, each segment of each track and each route
 * (waypoints alone are not, and what is inside `extensions` is not read);
 * of a `.kml`, each line, those of a `MultiGeometry` one each, and each
 * `gx:Track` (a `.kmz` is a zipped `.kml` and has to be unzipped first); of a
 * `.geojson` or `.json`, each line, in WGS 84 or in the system that the `crs`
 * of the file names, which is converted: SIRGAS 2000, SAD69, Corrego Alegre
 * 1970-72, the UTM zones of these and of WGS 84, Brazil Polyconic and
 * Pseudo-Mercator (x first, then y). Any other `crs`, or one that is a link,
 * is an error, and other geometries are left out, with a warning (to
 * `onWarning` in `matchTrace()`, else to the console). The id of a trace is
 * the name of its track, route or placemark, or the first that a GeoJSON
 * feature has of `trace_id` and `id` in its properties, its own `id`, and
 * `name`, when no other of the file has it, and else its number in the file,
 * from 1; the second trace of the same one has `/2` after it. Times and
 * heights are not read.
 */
export declare function readTrace(
  name: string,
  data: Uint8Array | ArrayBuffer | ArrayBufferView | string,
): TracePoint[];

/** A criterion of `tripOptions()`. */
export type TripCriterion = "TIME" | "FARE" | "TRANSFERS" | "WALK";

export interface TripOptionsOptions extends RoutingOptions {
  /** Required with public transport. */
  departureDatetime?: DateTime | null;
  /** Minutes of departure, one at a time from `departureDatetime` (default 10). */
  timeWindow?: number;
  /**
   * Some of `"TIME"` (door-to-door minutes from the departure minute),
   * `"FARE"` (needs a `fareStructure`), `"TRANSFERS"` (rides minus one; 0
   * without public transport) and `"WALK"` (minutes on foot: walked access
   * and egress legs and walks between stops). Default null: all four with a
   * `fareStructure`, all but `"FARE"` without one.
   */
  criteria?: TripCriterion[] | TripCriterion | null;
  /** At most this many options per pair, the first in `option` order (default Infinity). */
  maxOptions?: number;
  /**
   * Seconds to which minutes on foot are compared (default 60: the whole
   * minute, rounded), so that of two trips a few seconds of walking apart and
   * otherwise no better only one is returned; 1 compares the exact seconds.
   */
  walkResolution?: number;
  /** Route from every origin to every destination (default false: pair them row by row). */
  allToAll?: boolean;
  /** Build the legs of each option (default true). */
  itineraries?: boolean;
  /** Add the options of every departure minute (default false). */
  byDeparture?: boolean;
  /** A fare structure (default null): needed for the `"FARE"` criterion, gives every option its fare. */
  fareStructure?: FareStructure | null;
  /** The highest fare of a trip (default Infinity). */
  maxFare?: number;
  /** Plain rows for the legs instead of GeoJSON features (default false). */
  dropGeometry?: boolean;
  /** Add the `osm_link_ids` properties to each leg (default false), as in `detailedItineraries()`. */
  osmLinkIds?: boolean;
  /**
   * Add the trip, pattern, direction and stops of each ride to the legs
   * (default false), as in `detailedItineraries()`; they join to the
   * tables of `transitPatterns()`. A ride on a frequency-based route names
   * the trip of `frequencies.txt` it follows.
   */
  rideDetails?: boolean;
}

/**
 * One option of a pair: trips with the same street modes, the same routes
 * between the same stops and the same fare, transfers and minutes on foot,
 * not dominated at `n_departures` departure minutes. Times are those of its
 * best minute (the least total time); minutes have one decimal.
 */
export interface TripOptionRow {
  from_id: string | null;
  to_id: string | null;
  /** From 1, ordered by total time, then fare, transfers and minutes on foot. */
  option: number;
  total_time: number;
  /** With a fare structure only. */
  fare?: number;
  transfers: number;
  walk_time: number;
  departure_time: string;
  arrival_time: string;
  n_departures: number;
  first_departure: string;
  last_departure: string;
  /** The modes and route short names, as `"WALK > BUS 343 > WALK"`. */
  description: string;
}

/** One option on the frontier of one departure minute (`byDeparture`). */
export interface TripDepartureRow {
  from_id: string | null;
  to_id: string | null;
  option: number;
  departure_time: string;
  arrival_time: string;
  total_time: number;
}

/** One leg of an option, keyed by `from_id`, `to_id` and `option`, in the format of `detailedItineraries()`. */
export interface TripLegRow extends RideDetails {
  from_id: string | null;
  to_id: string | null;
  option: number;
  segment: number;
  mode: string;
  /** With a fare structure only: the fare paid up to the end of the leg. */
  cumulative_fare?: number;
  segment_duration: number;
  wait: number;
  distance: number;
  route: string;
  osm_id_list?: string;
  edge_id_list?: string;
  board_stop_id?: string | null;
  alight_stop_id?: string | null;
}

/** A leg of an option with its line (longitude, latitude), as a GeoJSON feature. */
export interface TripLegFeature {
  type: "Feature";
  properties: TripLegRow;
  geometry: { type: "LineString"; coordinates: [number, number][] };
}

/** The result of `tripOptions()`. */
export interface TripOptions {
  options: TripOptionRow[];
  /** The legs (null with `itineraries: false`). */
  itineraries: { type: "FeatureCollection"; features: TripLegFeature[] } | TripLegRow[] | null;
  /** Every minute's options (null without `byDeparture`). */
  departures: TripDepartureRow[] | null;
}

/**
 * A multi-criteria trip planner: for
 * each origin-destination pair, the trips that no other trip beats on all
 * the chosen criteria at once, at each departure minute of the window,
 * merged into options. Frequency-based routes are boarded at their expected
 * times (half a headway): no random draws. See the guide "Trip options".
 *
 * ```js
 * const res = await peabiru.tripOptions(network, { id: ["a"], lon: [-46.6290], lat: [-23.5563] },
 *   { id: ["c"], lon: [-46.6355], lat: [-23.5601] }, {
 *     departureDatetime: "2019-05-13 14:00:00", timeWindow: 3, itineraries: false,
 *   });
 * console.log(res.options.map((o) => `${o.total_time} min, ${o.walk_time} on foot: ${o.description}`));
 * ```
 */
export declare function tripOptions(
  network: Network,
  origins: Points,
  destinations: Points,
  options?: TripOptionsOptions,
): Promise<TripOptions>;

/**
 * A table of travel times given to `locateFacilities()` or
 * `floatingCatchment()` instead of a network: columns (or row objects)
 * `from_id` (demand point), `to_id` (site) and the minutes in
 * `travel_time_pXX` for the `percentile` or in `travel_time`, as
 * `travelTimeMatrix()` returns it. A pair that is absent or has a missing
 * time (`null`, `NaN`, `NA_INT32`) is unreachable; rows of other points
 * are ignored.
 */
export type TravelTimes =
  | { from_id: ArrayLike<string | number | null>; to_id: ArrayLike<string | number | null>; [column: string]: ArrayLike<unknown> }
  | Array<{ from_id: string | number | null; to_id: string | number | null; [column: string]: unknown }>;

/** The routing options the location functions pass on to `travelTimeMatrix()`. */
export type LocationRoutingOptions = Omit<TravelTimeMatrixOptions, "percentiles" | "outputDir" | "maxTripDuration">;

/** Options of `locateFacilities()`. */
export interface LocateFacilitiesOptions extends LocationRoutingOptions {
  /** The facilities already open (default: none). Their ids may not repeat those of the candidates. */
  existing?: Points | null;
  /** `"max_cover"` (default), `"set_cover"`, `"p_median"` or `"p_center"`. */
  model?: "max_cover" | "set_cover" | "p_median" | "p_center";
  /** How many new facilities to open (default 1). Fewer come back when no further site improves the objective. Ignored by `"set_cover"`. */
  nFacilities?: number;
  /**
   * The service standard of the covering models, in minutes: a point is
   * covered by a site at most this far (the cutoff included).
   * Required by `"max_cover"` and `"set_cover"`; null for the others.
   */
  cutoff?: number | null;
  /** The column of the demand points with their weights (residents, pupils...), finite and not negative; null (default) for 1 each. */
  demandColname?: string | null;
  /** The travel-time percentile used, 1 to 99 (default 50). */
  percentile?: number;
  /** The longest trip considered, in minutes. Default: `cutoff` (rounded up) for the covering models, 120 for the others. */
  maxTripDuration?: number | null;
  /** A table of travel times to use instead of routing; with it the network may be null, no routing option is taken and the points need only their `id`. */
  travelTimes?: TravelTimes | null;
  /** Improve the greedy solution by vertex substitution (default true); for `"set_cover"`, drop the sites the others make redundant. */
  swap?: boolean;
  /** `"max_cover"` stops opening sites when the best one left would cover less than this much demand (default 0). */
  minGain?: number;
  /** For `"set_cover"`, the share of the total demand to cover, what the existing facilities cover included: above 0 and at most 1 (default 1: every demand point some site can cover). Below 1 the answer is the fewest sites found that cover that share, chosen by the demand each newly covers; when the target is out of reach, all the demand that can be covered is. */
  coverage?: number;
  /**
   * For `"max_cover"`, how much demand one facility can serve: a positive
   * number, or the name of a numeric column of the candidates (and of the
   * existing facilities) with the capacity at each site. null (default): a
   * facility serves all the demand within the cutoff. With it a candidate
   * may open more than once (`sites` has one row per facility opened),
   * `nFacilities` counts facilities and may exceed the number of
   * candidates, `swap` has no effect, demand is served from the nearest
   * points first (a point may be served in part), and the existing
   * facilities serve first.
   */
  capacity?: number | string | null;
  /** For `"p_median"` and `"p_center"`, the minutes charged to a demand point that reaches no open facility (default: twice the longest travel time of the table). */
  unreachableTime?: number | null;
}

/** The result of `locateFacilities()`: three tables as objects of columns, and a summary. */
export interface FacilityLocation {
  /**
   * The new sites, ordered by what each adds: `marginal` is the demand
   * newly covered (or by how much the objective falls) and `cumulative`
   * the demand covered so far, existing facilities included (or the
   * objective so far). `lon` and `lat` when the candidates have them.
   */
  sites: { id: (string | null)[]; lon?: Float64Array; lat?: Float64Array; order: Int32Array; marginal: Float64Array; cumulative: Float64Array };
  /**
   * One row per candidate: `potential` is what it would add as the only
   * new facility (for the covering models, the demand not covered today
   * that it would cover alone).
   */
  candidates: { id: (string | null)[]; lon?: Float64Array; lat?: Float64Array; potential: Float64Array; chosen: boolean[]; units?: Int32Array };
  /**
   * One row per demand point: its weight, the nearest open facility
   * (existing or new) and the minutes to it (`null` and `NaN` when it
   * reaches none), and whether it is covered (within the cutoff of a
   * facility; for `"p_median"` and `"p_center"`, whether it reaches one).
   * With `capacity`, also `served`: the share of its demand that is served
   * (and `candidates` has `units`, the facilities opened at each).
   */
  demand: {
    id: (string | null)[]; lon?: Float64Array; lat?: Float64Array; demand: Float64Array;
    facility_id: (string | null)[]; travel_time: Float64Array; covered: boolean[]; served?: Float64Array;
  };
  /**
   * The objective is the demand covered (`"max_cover"`), the number of new
   * sites (`"set_cover"`), the demand-weighted minutes (`"p_median"`) or
   * the largest minutes (`"p_center"`): with the existing facilities only,
   * after the greedy construction and in the end. `covered_before` and
   * `covered` are null for `"p_median"` and `"p_center"`; `upper_bound`
   * (`"max_cover"`, else null) is a ceiling on the demand any choice of
   * `nFacilities` sites can cover, so `covered / upper_bound` is a floor
   * on the share of the optimum reached;
   * `unservable_demand` is the demand no site can serve.
   */
  /**
   * Only with `capacity`: who serves whom, one row per pair of demand
   * point and facility with demand served between them (`served` in the
   * unit of the demand). Existing facilities are included, and the
   * facilities opened at the same site are added up.
   */
  flows?: { demand_id: (string | null)[]; facility_id: (string | null)[]; served: Float64Array };
  summary: {
    model: string; n_sites: number; objective_before: number; objective_greedy: number; objective: number;
    covered_before: number | null; covered: number | null; upper_bound: number | null; total_demand: number; unservable_demand: number; n_swaps: number;
  };
}

/**
 * Where to open new facilities: among the candidate sites, the ones that
 * serve the demand points best, by maximal covering, location set
 * covering, p-median or p-center. The travel times from every demand
 * point to every site come from `travelTimeMatrix()` with the routing
 * options given, or from `travelTimes`. The existing facilities count
 * first: only the demand they leave uncovered, or the travel time they
 * leave, drives the choice.
 *
 * The models are solved by a greedy construction followed by vertex
 * substitution: good and reproducible solutions, not proven optimal. The
 * solver runs on the calling thread. See the guide "Facility location".
 *
 * ```js
 * // one new facility among the points, to cover the most jobs within 10 minutes on foot
 * const found = await peabiru.locateFacilities(network, points, points, {
 *   model: "max_cover", nFacilities: 1, cutoff: 10, demandColname: "jobs", mode: "WALK",
 * });
 * console.log(found.sites.id, found.summary.covered / found.summary.total_demand);
 * ```
 */
export declare function locateFacilities(
  network: Network | null,
  demand: Points,
  candidates: Points,
  options?: LocateFacilitiesOptions,
): Promise<FacilityLocation>;

/** Options of `distanceMatrix()`. */
export interface DistanceMatrixOptions {
  /** The longest distance kept, in metres (a pair that far apart is kept). Required. */
  maxDistance: number;
  /** Receives the warnings about the points (default: `console.warn`). */
  onWarning?: (message: string) => void;
}

/** The result of `distanceMatrix()`: one row per pair, as columns. */
export interface DistanceTable {
  from_id: (string | null)[];
  to_id: (string | null)[];
  /** Metres in a straight line. */
  distance: Float64Array;
}

/**
 * Straight-line distances between two sets of points: every pair of an
 * origin and a destination at most `maxDistance` metres apart, ordered as
 * the origins and, within each, as the destinations. It needs no network
 * and is synchronous (after `init()` in a browser). The result goes into
 * `travelTimes` of `locateFacilities()` and `floatingCatchment()`, with
 * the cutoff in metres, where the service standard is a distance or the
 * streets are not mapped well enough to route on.
 *
 * The distance is the great-circle one on a sphere of radius 6,367,450 m,
 * the same that measures the streets of a network. A pair at distance 0
 * is a pair.
 *
 * ```js
 * const near = peabiru.distanceMatrix(points, points, { maxDistance: 800 });
 * const found = await peabiru.locateFacilities(null, points, points, {
 *   model: "max_cover", nFacilities: 2, cutoff: 800, demandColname: "jobs", travelTimes: near,
 * });
 * ```
 */
export declare function distanceMatrix(origins: Points, destinations: Points, options: DistanceMatrixOptions): DistanceTable;

/** A table as an object of columns or an array of row objects. */
export type Table = { [column: string]: ArrayLike<unknown> } | Array<{ [column: string]: unknown }>;

/** Options of `allocateBudget()`. */
export interface AllocateBudgetOptions {
  /** How many facilities to share out. Fewer are given when the groups have no more facilities that add anything. Required. */
  budget: number;
  /** One row per group: `group`, `total` (its demand) and, optionally, `covered` (the demand covered before any new facility; 0 without the column). Required by `"maximin"`; without it the shares are NaN. A group may have no row in the curves. */
  groups?: Table | null;
  /** `"utilitarian"` (default): each facility where it adds most. `"maximin"`: each facility to the group with the lowest share of its demand covered. */
  criterion?: "utilitarian" | "maximin";
  /** The name of a column of `groups` with the weight of each group, above zero (default: every group weighs 1). `"utilitarian"` multiplies the gains of a group by its weight; `"maximin"` divides its share covered by it. */
  weights?: string | null;
  /** The name of a column of `groups` with the priority tier of each group, a whole number from 0, the lowest served first (default: one tier). A facility only goes to a group when no group of a lower tier has one left to open that adds anything. */
  tiers?: string | null;
  /** The name of a column of booleans of `groups`: whether each group may receive facilities (default: all may). The others get none and still count in `covered` and in `lowest_share`. */
  eligible?: string | null;
}

/** The result of `allocateBudget()`: two tables as objects of columns. */
export interface BudgetAllocation {
  /**
   * One row per facility, in the order they are given: the demand covered
   * in all the groups after it (what was covered before included) and the
   * lowest share covered among the groups (NaN without `groups`). The
   * first `k` rows are the answer for a budget of `k`.
   */
  steps: { order: Int32Array; group: string[]; marginal: Float64Array; covered: Float64Array; lowest_share: Float64Array };
  /** One row per group: how many facilities it gets, what they add, the demand covered, its share (NaN without `groups`) and `priority`, the order in which the groups get their first facility (1 for the first group to receive one, `null` for a group that gets none). */
  groups: { group: string[]; units: Int32Array; gained: Float64Array; covered: Float64Array; share: Float64Array; priority: Array<number | null> };
}

/**
 * Share a budget of facilities among groups (municipalities, districts),
 * given what the first, second, third... new facility adds in each: the
 * rows of `curves` have `group` and `marginal`, those of a group in the
 * order of its facilities (or ordered by a column `order`). The curves
 * come from `locateFacilities()` with `model: "max_cover"` and
 * `swap: false`, one call per group asking for as many facilities as there
 * are candidates.
 *
 * With `"utilitarian"` each facility goes where the next one adds most,
 * which covers the most demand possible for every budget, since the gains
 * of a group do not increase (marginal analysis). With `"maximin"` each
 * goes to the group with the lowest share of its demand covered that
 * still has a facility to open, which gives the highest possible lowest
 * share. Ties go to the larger gain, then to the group listed first. The
 * difference between the `covered` of the two criteria is what the fairer
 * allocation costs. Synchronous (after `init()` in a browser).
 *
 * Three columns of `groups`, named in `weights`, `tiers` and `eligible`,
 * change who comes first: a weight per group (the weighted gains still do
 * not increase, so `"utilitarian"` gives the largest weighted sum for
 * every budget), a priority tier per group (the lowest first; within the
 * tier the criterion decides) and whether the group may receive
 * facilities at all. The result is never weighted: gains, demand covered
 * and shares are demand as given, over every group.
 *
 * ```js
 * const curves = {
 *   group: ["north", "north", "north", "south", "south"],
 *   marginal: [500, 200, 50, 400, 300],
 * };
 * const groups = { group: ["north", "south"], covered: [1000, 0], total: [2000, 1000] };
 * const most = peabiru.allocateBudget(curves, { budget: 3, groups });
 * const fair = peabiru.allocateBudget(curves, { budget: 3, groups, criterion: "maximin" });
 * console.log(most.steps.group, fair.steps.group);
 * // the south counts double
 * const weighted = peabiru.allocateBudget(curves, {
 *   budget: 3, groups: { ...groups, weight: [1, 2] }, weights: "weight",
 * });
 * console.log(weighted.groups.priority);
 * ```
 */
export declare function allocateBudget(curves: Table, options: AllocateBudgetOptions): BudgetAllocation;

/** Options of `floatingCatchment()`. */
export interface FloatingCatchmentOptions extends LocationRoutingOptions {
  /**
   * The catchment in minutes: with `"step"`, a pair counts in full up to
   * it (the cutoff included); for the other functions, as in
   * `accessibility()`. null only with `"fixed_exponential"`.
   */
  cutoff?: number | null;
  /** `"step"` (default: the two-step floating catchment area), or `"exponential"`, `"fixed_exponential"`, `"linear"`, `"logistic"` for the enhanced form, in which nearer pairs weigh more. */
  decayFunction?: "step" | "exponential" | "fixed_exponential" | "linear" | "logistic";
  /** The parameter of `"fixed_exponential"`, `"linear"` and `"logistic"`, as in `accessibility()`. */
  decayValue?: number | null;
  /** The column of the demand points with their weights; null (default) for 1 each. */
  demandColname?: string | null;
  /** The column of the facilities with their capacities; null (default) for 1 each. */
  supplyColname?: string | null;
  /** The travel-time percentile used, 1 to 99 (default 50). */
  percentile?: number;
  /** The longest trip considered, in minutes. Default: `cutoff` (rounded up) for `"step"`, 120 for the other functions. */
  maxTripDuration?: number | null;
  /** A table of travel times to use instead of routing (see `LocateFacilitiesOptions`). */
  travelTimes?: TravelTimes | null;
}

/** The result of `floatingCatchment()`: two tables as objects of columns. */
export interface FloatingCatchment {
  /** One row per demand point: its weight and `accessibility`, supply per unit of demand. */
  demand: { id: (string | null)[]; lon?: Float64Array; lat?: Float64Array; demand: Float64Array; accessibility: Float64Array };
  /** One row per facility: its supply, the weighted demand in its catchment and their ratio (0 when the catchment holds no demand). */
  supply: { id: (string | null)[]; lon?: Float64Array; lat?: Float64Array; supply: Float64Array; catchment_demand: Float64Array; ratio: Float64Array };
}

/**
 * Supply against demand around each place, by the two-step floating
 * catchment area: the supply of each facility is divided by the demand
 * within its catchment, and each demand point adds up the ratios of the
 * facilities within its catchment. With a decay function other than
 * `"step"`, nearer pairs weigh more in both steps. The sum of demand times
 * `accessibility` equals the supply of the facilities that have any demand
 * in their catchment. See the guide "Facility location".
 *
 * ```js
 * const clinic = { id: ["clinic"], lon: [-46.6321], lat: [-23.5577], places: [300] };
 * const fca = await peabiru.floatingCatchment(network, points, clinic, {
 *   cutoff: 20, demandColname: "jobs", supplyColname: "places", mode: "WALK",
 * });
 * console.log(fca.demand.id, fca.demand.accessibility);
 * ```
 */
export declare function floatingCatchment(
  network: Network | null,
  demand: Points,
  supply: Points,
  options?: FloatingCatchmentOptions,
): Promise<FloatingCatchment>;

/**
 * A fare structure: the global settings, three tables as objects of
 * columns, and the debug settings. Made by `setupFareStructure()` or read
 * by `readFareStructure()`, and changed by editing its columns.
 */
export interface FareStructure {
  /** Most transfers with a discount (default 1; null for none). */
  max_discounted_transfers: number | null;
  /** Minutes between the boardings of a discounted transfer (default 120). */
  transfer_time_allowance: number | null;
  /** Highest fare of a trip (Infinity: no cap). */
  fare_cap: number;
  /**
   * One row per fare type: its name, whether its transfers are unlimited,
   * whether a transfer to the same route is allowed, whether the route's
   * own fare is used, and its fare.
   */
  fares_per_type: {
    type: (string | null)[];
    unlimited_transfers: boolean[];
    allow_same_route_transfer: boolean[];
    use_route_fare: boolean[];
    fare: number[];
  };
  /** The fare of two rides together, for the pairs of fare types with a discount. */
  fares_per_transfer: { first_leg: (string | null)[]; second_leg: (string | null)[]; fare: number[] };
  /** The fare type of each GTFS route, matched by `agency_id` and `route_id`; a route of the network missing from it is an error. */
  fares_per_route: {
    agency_id: (string | null)[];
    agency_name: (string | null)[];
    route_id: (string | null)[];
    route_short_name: (string | null)[];
    route_long_name: (string | null)[];
    mode: (string | null)[];
    route_fare: number[];
    fare_type: (string | null)[];
  };
  /** Kept as given; no debug file is written. */
  debug_settings: { output_file: string; trip_info: string };
}

/** Options of `setupFareStructure()`. */
export interface SetupFareStructureOptions {
  /** One fare type per mode (`"MODE"`, the default), per agency (`"AGENCY_ID"`, `"AGENCY_NAME"`) or one for all routes (`"GENERIC"`). */
  by?: string;
  /** A `.csv` path, kept in `debug_settings` (default null). */
  debugPath?: string | null;
  /** `"MODE"`, `"ROUTE"` (the default with a `debugPath`) or `"MODE_ROUTE"`, kept in `debug_settings`; needs a `debugPath`. */
  debugInfo?: string | null;
}

/**
 * A fare structure for the routes of a network in which every route, fare
 * type and transfer between two types costs `baseFare` (at least 0, read
 * as a 32-bit float), with one fare type per mode, per agency or for all
 * routes (`by`). Edit its columns to set other fares.
 *
 * ```js
 * const fares = await peabiru.setupFareStructure(network, 4.4);
 * console.log(fares.fares_per_type.type, fares.fares_per_route.route_id.length, "routes");
 * ```
 */
export declare function setupFareStructure(
  network: Network,
  baseFare: number,
  options?: SetupFareStructureOptions,
): Promise<FareStructure>;

/**
 * A fare structure read from the bytes of a `.zip` file of fare structure
 * CSV files (written by `writeFareStructure()`, for example), whose text is in
 * `encoding`: `"UTF-8"` (default), `"Latin-1"` or `"unknown"`. Synchronous;
 * needs the module loaded (`init()` or `buildNetwork()` first).
 *
 * ```js
 * const bytes = peabiru.writeFareStructure(await peabiru.setupFareStructure(network, 4.4));
 * const fares = peabiru.readFareStructure(bytes);
 * console.log(fares.fare_cap, fares.fares_per_type.fare);
 * ```
 */
export declare function readFareStructure(
  bytes: Uint8Array | ArrayBuffer | ArrayBufferView,
  encoding?: "UTF-8" | "unknown" | "Latin-1",
): FareStructure;

/**
 * The bytes of a fare structure `.zip` file: one CSV file for the global
 * settings and one per table, deflated. Synchronous; needs the
 * module loaded. Throws when the structure is not one.
 *
 * ```js
 * const bytes = peabiru.writeFareStructure(await peabiru.setupFareStructure(network, 4.4));
 * console.log(bytes.length, "bytes"); // in Node: await writeFile("fares.zip", bytes)
 * ```
 */
export declare function writeFareStructure(fareStructure: FareStructure): Uint8Array;

/** Options of `paretoFrontier()`. */
export interface ParetoFrontierOptions
  extends Omit<RoutingOptions, "drawsPerMinute" | "newCarspeeds" | "carspeedScale" | "newLts"> {
  /** As in the other functions, but `["WALK", "TRANSIT"]` by default. */
  mode?: string | string[];
  /** Required with public transport. */
  departureDatetime?: DateTime | null;
  /** Minutes of departure times, from `departureDatetime` on (default 10), sampled once a minute. */
  timeWindow?: number;
  /** 1 to 5 distinct whole numbers from 1 to 99 (default 50). */
  percentiles?: number | number[];
  /**
   * Required: the fare structure (see `fareStructure` of
   * `travelTimeMatrix()`).
   */
  fareStructure?: FareStructure;
  /** Required: the fare cutoffs, at least 0, distinct. */
  fareCutoffs?: number | number[];
}

/**
 * Columns of a Pareto frontier: one row per origin, destination,
 * percentile and fare cutoff at which the travel time changes.
 * `monetary_cost` is the cutoff as the router reads it, a 32-bit float (4.4 is
 * 4.400000095367432).
 */
export interface ParetoFrontierTable {
  from_id: (string | null)[];
  to_id: (string | null)[];
  percentile: Int32Array;
  travel_time: Int32Array;
  monetary_cost: Float64Array;
}

/**
 * The trade-off between travel time and fare: for each origin, destination
 * and percentile, the travel time within each fare cutoff, one row per
 * cutoff at which it changes. Routed with the multi-criteria router
 * (McRAPTOR) over one departure time per minute of the window. Every
 * option is in `ParetoFrontierOptions` and `RoutingOptions`.
 *
 * ```js
 * const frontier = await peabiru.paretoFrontier(network, points, points, {
 *   departureDatetime: "2019-05-13 14:00:00",
 *   fareStructure: await peabiru.setupFareStructure(network, 4.4),
 *   fareCutoffs: [0, 4.4, 8.8],
 *   seed: 42,
 * });
 * console.log(frontier.from_id.length, "rows", frontier.monetary_cost[0]);
 * ```
 */
export declare function paretoFrontier(
  network: Network,
  origins: Points,
  destinations: Points,
  options?: ParetoFrontierOptions,
): Promise<ParetoFrontierTable>;

/**
 * Options of `isochrone()`: those of the routing functions (no fares,
 * scenarios or `outputDir`), plus its own.
 */
export interface IsochroneOptions
  extends Omit<RoutingOptions, "newCarspeeds" | "carspeedScale" | "newLts" | "outputDir" | "maxTripDuration"> {
  /** As in the other functions, but `"transit"` by default (case does not matter). */
  mode?: string | string[];
  /** `"walk"` by default (case does not matter). */
  modeEgress?: string;
  /**
   * Minutes that delimit the isochrones (default `[0, 15, 30]`): finite and
   * at least 0, sorted and made distinct, 0 added; one must be above 0.
   * The largest is the trip limit.
   */
  cutoffs?: number | number[];
  /** Web Mercator zoom level, 9 to 12, of the grid the polygons are made from (default 10). */
  zoom?: number;
  /** `true` (default) for polygons, `false` for the street segments reached. */
  polygonOutput?: boolean;
  /** Required with public transport; the current time otherwise (default null). */
  departureDatetime?: DateTime | null;
  /** Minutes of departure times, from `departureDatetime` on (default 10). */
  timeWindow?: number;
  /**
   * 1 to 5 distinct values from 1 to 99: one set of polygons per
   * percentile; null (default) means 50. Must be null for lines.
   */
  percentiles?: number | number[] | null;
  /** Accepted and not used: the trip limit comes from the cutoffs. */
  maxTripDuration?: number;
}

/** Properties of a polygon isochrone. */
export interface IsochronePolygonProperties {
  id: string | null;
  /** The cutoff, minutes. */
  isochrone: number;
  /** Such as `"p50"`. */
  percentile: string;
}

/** Properties of a line isochrone: the street segment, with the properties of `StreetEdgeProperties`. */
export interface IsochroneLineProperties {
  id: string | null;
  /** The directed edge index, as a string. */
  edge_index: string;
  osm_id: number;
  /** The smallest cutoff at or above the travel time, minutes. */
  isochrone: number;
  /** The travel time to the segment, minutes. */
  travel_time_p50: number;
  from_vertex: number;
  to_vertex: number;
  street_class: "MOTORWAY" | "PRIMARY" | "SECONDARY" | "TERTIARY" | "OTHER";
  /** Metres. */
  length: number;
  walk: boolean;
  car: boolean;
  /** km/h. */
  car_speed: number;
  bicycle: boolean;
  bicycle_lts: number;
}

/** A GeoJSON feature (coordinates `[lon, lat]`, WGS 84). */
export interface Feature<G, P> {
  type: "Feature";
  properties: P;
  geometry: G;
}

/** A GeoJSON MultiPolygon: polygons of rings (shell first, then holes), every ring closed. */
export interface MultiPolygon {
  type: "MultiPolygon";
  coordinates: [number, number][][][];
}

/** A GeoJSON LineString. */
export interface LineString {
  type: "LineString";
  coordinates: [number, number][];
}

/** A GeoJSON FeatureCollection. */
export interface FeatureCollection<G, P> {
  type: "FeatureCollection";
  features: Feature<G, P>[];
}

/**
 * The areas, or the street segments, reached from each origin within each
 * cutoff. With `polygonOutput: true` (the default), one `MultiPolygon`
 * feature per origin, percentile (ascending) and cutoff (descending),
 * empty when nothing is reached, made by interpolating the travel times on
 * a Web Mercator grid (`zoom`) and tracing their contours with isoband's
 * algorithm; with `polygonOutput: false`, one `LineString` per street
 * segment reached, by origin, then band and travel time descending. Every
 * option is in `IsochroneOptions`.
 *
 * ```js
 * const iso = await peabiru.isochrone(network, points, {
 *   mode: "WALK",
 *   cutoffs: [5, 10],
 * });
 * console.log(iso.features.map((f) => `${f.properties.id} ${f.properties.isochrone} min`));
 * ```
 *
 * The polygons are always MultiPolygons, as the contouring (a port of
 * isoband) gives them: not repaired and not snapped to 1e-7 degrees, with
 * the same rings on every platform.
 */
export declare function isochrone(
  network: Network,
  origins: Points,
  options: IsochroneOptions & { polygonOutput: false },
): Promise<FeatureCollection<LineString, IsochroneLineProperties>>;
export declare function isochrone(
  network: Network,
  origins: Points,
  options?: IsochroneOptions,
): Promise<FeatureCollection<MultiPolygon, IsochronePolygonProperties>>;

/** Options of `findSnap()`. */
export interface FindSnapOptions {
  /** The largest distance in metres within which to snap (default 1600). */
  radius?: number;
  /** The mode whose streets the points snap to (default `"WALK"`). */
  mode?: "WALK" | "BICYCLE" | "CAR";
  /** Receives the warnings about the points; by default `console.warn`. */
  onWarning?: WarningHandler;
  /** Aborts the call. */
  signal?: AbortSignal;
}

/** Where points snap to the streets: one row per point. */
export interface SnapTable {
  point_id: (string | null)[];
  lat: Float64Array;
  lon: Float64Array;
  /** Where the point snaps; NaN where it does not. */
  snap_lat: Float64Array;
  snap_lon: Float64Array;
  /** Metres from the point to where it snaps (haversine on a sphere of radius 6,367,450 m); NaN where it does not snap. */
  distance: Float64Array;
  found: boolean[];
}

/**
 * Where points snap to the street network: for each point, the nearest
 * point of a street the mode may use, first within 300 metres and then
 * within `radius`. A point that does not snap is not routed.
 *
 * ```js
 * const snap = await peabiru.findSnap(network, points, { mode: "CAR" });
 * console.log(snap.point_id, snap.distance, snap.found);
 * ```
 */
export declare function findSnap(network: Network, points: Points, options?: FindSnapOptions): Promise<SnapTable>;

/** A GeoJSON Polygon: rings of `[lon, lat]`, shell first, every ring closed. */
export interface Polygon {
  type: "Polygon";
  coordinates: [number, number][][];
}

/** A GeoJSON Point. */
export interface Point {
  type: "Point";
  coordinates: [number, number];
}

/**
 * The bounding box of the street network: the envelope of the street
 * layer, which covers every OpenStreetMap node of the ways streets were
 * made from. The ferries of a network built with `roadFeatures` are left out of
 * it, and may go beyond it. `output` is `"polygon"` (the default, a Polygon
 * whose ring starts at the south-west corner and goes counter-clockwise),
 * `"bbox"` (the GeoJSON bbox `[xmin, ymin, xmax, ymax]`) or `"vector"` (an
 * object).
 *
 * ```js
 * console.log(await peabiru.streetNetworkBbox(network, "vector"));
 * ```
 */
export declare function streetNetworkBbox(network: Network, output: "vector"): Promise<{ xmin: number; ymin: number; xmax: number; ymax: number }>;
export declare function streetNetworkBbox(network: Network, output: "bbox"): Promise<[number, number, number, number]>;
export declare function streetNetworkBbox(network: Network, output?: "polygon"): Promise<Polygon>;

/** Properties of a street vertex. */
export interface StreetVertexProperties {
  /** The vertex index in the network. */
  index: number;
  park_and_ride: boolean;
  /** Always false: bike sharing is not loaded. */
  bike_sharing: boolean;
}

/** Properties of a directed street edge. */
export interface StreetEdgeProperties {
  /** The directed edge index in the network. */
  edge_index: number;
  /** The OpenStreetMap way the edge comes from. */
  osm_id: number;
  from_vertex: number;
  to_vertex: number;
  street_class: "MOTORWAY" | "PRIMARY" | "SECONDARY" | "TERTIARY" | "OTHER";
  /** Metres. */
  length: number;
  /** Whether walking may use the edge. */
  walk: boolean;
  /** Whether driving may use the edge. */
  car: boolean;
  /** km/h. */
  car_speed: number;
  /** Whether cycling may use the edge. */
  bicycle: boolean;
  /** The level of traffic stress for cyclists, 1 to 4. */
  bicycle_lts: number;
}

/** Options of the functions that only read the network. */
export interface InspectOptions {
  /** Aborts the call. */
  signal?: AbortSignal;
}

/**
 * The street network as GeoJSON: `vertices`, the Points at the ends of
 * street edges, and `edges`, every directed street edge as a LineString
 * (the connectors of transit stops and park-and-rides left out), in the
 * network's order.
 *
 * ```js
 * const { vertices, edges } = await peabiru.streetNetworkToSf(network);
 * console.log(vertices.features.length, edges.features.length, edges.features[0].properties);
 * ```
 */
export declare function streetNetworkToSf(network: Network, options?: InspectOptions): Promise<{
  vertices: FeatureCollection<Point, StreetVertexProperties>;
  edges: FeatureCollection<LineString, StreetEdgeProperties>;
}>;

/** Options of `streetEdges()`. */
export interface StreetEdgesOptions extends InspectOptions {
  /** Receives the warning about a network without street names; by default `console.warn`. */
  onWarning?: WarningHandler;
}

/**
 * One street edge, from `streetEdges()`. A text is null where the way does not
 * have the tag. The last four are there only on a network built with
 * `roadFeatures: true`; `toll`, `ferry` and `unpaved` are what `avoid` goes by.
 */
export interface StreetEdgeRow {
  /** The edge, as asked for. */
  edge_id: number;
  /** The OpenStreetMap way it was made from; negative for the connectors of transit stops and park-and-rides, which are made from no way. */
  osm_id: number;
  /** The name of the street. */
  name: string | null;
  /** The number of the road (`"BR-101"`). */
  ref: string | null;
  /**
   * Where the edge leads, as signposted: the way's `destination:forward` or
   * `destination:backward`, whichever is that of the edge's direction, or
   * its `destination` when cars may take the way in one direction only, for
   * the edge of that direction. Several places are separated by semicolons,
   * as they are tagged.
   */
  destination: string | null;
  /** The numbers of the roads the edge leads to (`destination:ref`, by the same rule). */
  destination_ref: string | null;
  /** The number of the exit (`junction:ref`). */
  junction_ref: string | null;
  /** The way's `highway` tag (`"trunk"`, `"motorway_link"`, `"residential"`), finer than `class`. */
  highway: string | null;
  /**
   * `"MOTORWAY"`, `"PRIMARY"`, `"SECONDARY"`, `"TERTIARY"` or `"OTHER"`,
   * the `street_class` of `streetNetworkToSf()` (ramps and trunk roads are
   * `"OTHER"`).
   */
  class: string;
  /** Whether the way is a roundabout. */
  roundabout: boolean;
  /** Whether the way is a ramp: a `highway` that ends in `_link`. */
  ramp: boolean;
  /** The length of the edge in metres. */
  length_m: number;
  /**
   * What the street is made of, by its `surface` tag (the worst of several
   * values) or, without one, its `tracktype`: one of the seven groups of
   * `SurfaceSpeeds` (`roughPaved` there), from the best to the worst. Null where the tags do not
   * say it, and for ferries and connectors.
   */
  surface?: "paved" | "rough_paved" | "cobble" | "compacted" | "gravel" | "earth" | "soft" | null;
  /** Whether the street has a toll (`toll=yes`). */
  toll?: boolean;
  /** Whether the edge is a ferry. */
  ferry?: boolean;
  /**
   * Whether the street is unpaved: `surface` is `"compacted"`, `"gravel"`,
   * `"earth"` or `"soft"`, or is null and the street was taken for unpaved by
   * its class and the streets around it (the rule is in `roadFeatures` of
   * `buildNetwork()`).
   */
  unpaved?: boolean;
}

/**
 * The name, number, destination, class and length of given edges of the
 * street network, one row each in the order given (an edge given twice has
 * two rows): what a driving instruction says of the streets of an
 * itinerary, whose edges `detailedItineraries()` and `tripOptions()` list
 * with `osmLinkIds: true`. `edgeIds` are whole numbers from 0, as
 * `edge_index` of `streetNetworkToSf()`, or an `edge_id_list` of an
 * itinerary, a string such as `"[12, 14, 20]"`; rejects for an id that is
 * not an edge of the network.
 *
 * ```js
 * const named = await peabiru.buildNetwork({ pbf, streetNames: true });
 * for (const e of await peabiru.streetEdges(named, "[2, 10, 11]")) {
 *   console.log(e.name, e.class, `${e.length_m.toFixed(0)} m`);
 * }
 * named.free();
 * ```
 *
 * The texts and `ramp` come from the tags of the OpenStreetMap ways, which
 * a network keeps only when it is built with `streetNames: true`. On any
 * other network they are null, and `ramp` is false, whatever the street,
 * with a warning (`onWarning`); the other columns are the same either way.
 * `network.info().street_names` says whether a network has them.
 *
 * On a network built with `roadFeatures: true` each row also has the `surface`
 * of the street and whether it has a `toll`, is a `ferry` or is `unpaved`.
 *
 * An itinerary lists the edges it starts and ends on, which it travels only
 * in part, and of a roundabout the first edge travelled alone, so the
 * lengths given here do not add up to its distance.
 *
 * The ids are those of this network. One built from other data, or a
 * scenario that adds stops to this one (`applyTransitScenario()`), numbers
 * its edges its own way: give the edges of an itinerary to the network that
 * routed it.
 */
export declare function streetEdges(network: Network, edgeIds: Numbers | string, options?: StreetEdgesOptions): Promise<StreetEdgeRow[]>;

/** Properties of a transit stop. */
export interface TransitStopProperties {
  stop_index: number;
  /** Prefixed by the feed id (`feed:stop`). */
  stop_id: string;
  /** null when blank. */
  stop_name: string | null;
  linked_to_street: boolean;
}

/** Properties of a transit route (one per trip pattern); null where blank. */
export interface TransitRouteProperties {
  agency_id: string | null;
  agency_name: string | null;
  route_id: string;
  long_name: string | null;
  short_name: string | null;
  /** The mode of the GTFS `route_type`, such as `"BUS"`. */
  mode: string;
}

/**
 * The public transport network as GeoJSON: `stops`, one Point per stop (a
 * stop not linked to the streets has a null geometry), and `routes`, one
 * feature per trip pattern, whose line is the GTFS shape of the trip that
 * made the pattern or, without one, the positions of its linked stops.
 * Patterns without a line are left out, and a line whose points are all
 * the same is a Point.
 *
 * ```js
 * const { stops, routes } = await peabiru.transitNetworkToSf(network);
 * console.log(stops.features.length, "stops,", routes.features.length, "routes", routes.features[0].properties);
 * ```
 */
export declare function transitNetworkToSf(network: Network, options?: InspectOptions): Promise<{
  stops: FeatureCollection<Point | null, TransitStopProperties>;
  routes: FeatureCollection<LineString | Point, TransitRouteProperties>;
}>;

/** Options of `transitPatterns()`. */
export interface TransitPatternsOptions extends InspectOptions {
  /** Add the table `stop_times`, one row per trip and stop (default false; large on a metropolitan network). */
  stopTimes?: boolean;
}

/** One trip pattern: the trips of a route that call at the same stops in the same order with the same boarding and alighting rules. */
export interface PatternRow {
  /** The number of the pattern, from 0: the patterns are numbered as the network holds them. */
  pattern: number;
  /** As in the feed. */
  route_id: string;
  /** The GTFS `direction_id` of its trips, 0 or 1; null when they have none or do not agree. */
  direction_id: number | null;
  /** As the rides of itineraries name it: `"BUS"`, `"RAIL"`, `"SUBWAY"`, ... */
  mode: string;
  n_stops: number;
  n_trips: number;
  /** The GTFS shape its rides are drawn along; null without one. */
  shape_id: string | null;
}

/** One stop of a pattern. */
export interface PatternStopRow {
  pattern: number;
  /**
   * The position of the stop in the pattern, from 1. It is not the
   * `stop_sequence` of the feed, whose numbers can differ between the trips
   * of a pattern.
   */
  stop_sequence: number;
  /** `"<feed>:<stop_id>"`, as in `transitNetworkToSf()` and in the `board_stop_id` of itineraries. */
  stop_id: string;
  /** Whether vehicles can be boarded there. */
  pickup: boolean;
  /** Whether vehicles can be left there. */
  dropoff: boolean;
  /**
   * Metres from the first stop of the pattern along the line itineraries
   * draw for its rides: the difference between two stops is the `distance`
   * of a ride between them, before rounding. null for the stops of a
   * pattern whose line cannot be drawn, such as one without a shape with a
   * stop that is not linked to the streets.
   */
  shape_dist: number | null;
}

/** One trip of a pattern. */
export interface PatternTripRow {
  /** As in the feed; with feeds that share trip ids, a trip is named by `pattern` and `trip_id` together. */
  trip_id: string;
  pattern: number;
  service_id: string;
  direction_id: number | null;
  /** Seconds after midnight of the service day (above 86400 past midnight). */
  first_departure: number;
  /** Seconds, as `first_departure`. */
  last_arrival: number;
  /** A trip of `frequencies.txt`: its times are a template counted from the start of each vehicle. */
  frequency: boolean;
}

/** One period of a frequency trip: a row of `frequencies.txt` the network routes on. */
export interface PatternFrequencyRow {
  trip_id: string;
  pattern: number;
  /** Seconds after midnight: a vehicle leaves the first stop at `start` and every `headway` after it, before `end`. */
  start: number;
  end: number;
  /** Seconds between vehicles. */
  headway: number;
  /** Whether the feed fixes those times (GTFS `exact_times = 1`) or only gives the headway. */
  exact_times: boolean;
}

/** The time of one trip at one stop. */
export interface PatternStopTimeRow {
  trip_id: string;
  pattern: number;
  /** As in `pattern_stops`. */
  stop_sequence: number;
  /** Seconds, as in `trips`. */
  arrival: number;
  departure: number;
}

/**
 * The trip patterns and timetables of the network as tables: the
 * patterns, the stops of each in order, the trips (by pattern and first
 * departure), the periods of the frequency trips (`frequencies`, in the
 * order of the trips and then by start; empty when the feeds have none)
 * and, with `stopTimes`, the time of every trip at every stop
 * (`stop_times`, null without). They are the timetable the network routes
 * on: trips left out when it was built and on-demand trips are not there,
 * and a stop time without a time has the one routing uses (interpolated
 * between the timed stops). A network without public transport gives
 * empty tables. With `rideDetails`, the legs of `detailedItineraries()`
 * and `tripOptions()` name the pattern, the trip and the stops of each
 * ride, and join to these tables (see the option `rideDetails` of `detailedItineraries()`).
 *
 * ```js
 * const { patterns, pattern_stops, trips } = await peabiru.transitPatterns(network);
 * console.log(patterns.length, "patterns,", trips.length, "trips;", pattern_stops[0]);
 * ```
 */
export declare function transitPatterns(network: Network, options?: TransitPatternsOptions): Promise<{
  patterns: PatternRow[];
  pattern_stops: PatternStopRow[];
  trips: PatternTripRow[];
  frequencies: PatternFrequencyRow[];
  stop_times: PatternStopTimeRow[] | null;
}>;

/** A time band as an object. */
export interface TimeBandObject {
  /** A time of day, `"HH:MM"` or `"HH:MM:SS"`: the band holds it. */
  start: string;
  /** A time of day: the band ends before it. */
  end: string;
}

/** A time band: `[start, end]` or `{ start, end }`, times of day as `"HH:MM"` or `"HH:MM:SS"`. */
export type TimeBand = [string, string] | TimeBandObject;

/** Options of `transitSupply()`. */
export interface TransitSupplyOptions extends InspectOptions {
  /** The date: `"YYYY-MM-DD"` or a Date (its local date). Required. */
  date: string | Date;
  /**
   * The time bands. A band holds its start and not its end; times can
   * pass `"24:00"`, as GTFS times do after midnight; bands must not
   * overlap. Left out: the whole service day in one band, from 00:00 to
   * 24:00, stretched to whole hours to hold every departure when some are
   * outside it.
   */
  timeBands?: TimeBand[];
  /** What a row is the supply of: `["route_id", "direction_id"]` (the default), `"route_id"` or `"pattern"` (the trip patterns of `transitPatterns()`). */
  by?: ["route_id", "direction_id"] | ["direction_id", "route_id"] | "route_id" | "pattern" | ["route_id"] | ["pattern"];
  /** Seconds a vehicle stands at each end of a round trip, in `cycle_time` (default 600). */
  layover?: number;
  /** Receives the warning about routes without `direction_id`; by default `console.warn`. */
  onWarning?: WarningHandler;
}

/** The supply of one group (a route and direction, a route or a pattern) in one time band. */
export interface TransitSupplyRow {
  /** With `by: "pattern"` only: the number of the pattern, from 0. */
  pattern?: number;
  /** As in the feed. */
  route_id: string;
  route_short_name: string | null;
  /** `"BUS"`, `"RAIL"`, `"SUBWAY"`, ... */
  mode: string;
  /** With the default `by` only: 0, 1, or null for the trips without a `direction_id`. */
  direction_id?: number | null;
  /** The position of the band in `timeBands`, from 1. */
  band: number;
  /** Seconds after midnight. */
  band_start: number;
  band_end: number;
  /** Trips that leave their first stop in the band. */
  trips: number;
  /** Seconds after midnight of the service day (above 86400 past midnight). */
  first_departure: number;
  last_departure: number;
  /** Mean seconds between consecutive departures in the band (the last minus the first over the trips minus one); null with fewer than two trips. */
  headway_mean: number | null;
  /** The largest number of seconds between two consecutive departures; null with fewer than two trips. */
  headway_max: number | null;
  /** Seconds from the departure from the first stop to the arrival at the last: the median of the trips. */
  running_time_median: number;
  /** Their 10th percentile. */
  running_time_p10: number;
  /** Their 90th percentile. */
  running_time_p90: number;
  /** Metres of the line of the trips' pattern (the `shape_dist` of its last stop in `transitPatterns()`), the mean over the trips when they are of several patterns; null when the line of one of them cannot be measured. */
  distance: number | null;
  /** `distance` over the median running time, km/h. */
  speed_kmh: number | null;
  /** Hours of the trips added up. */
  vehicle_hours: number;
  /** Kilometres of the trips added up; null when `distance` is. */
  vehicle_km: number | null;
  /** Seconds of a round trip, as a planning formula (see `transitSupply()`); null with `by: "route_id"`. */
  cycle_time: number | null;
  /** `cycle_time / headway_mean`, rounded up; null without either. */
  vehicles: number | null;
  /** Whether `cycle_time` assumes that the way back takes as long as the way of the row; null with `by: "route_id"`. */
  cycle_assumed: boolean | null;
}

/**
 * What the timetable of a network offers on a date: for each route and
 * direction (or route, or trip pattern) and each time band, the trips,
 * the headways, the running times, the length and speed of the line, the
 * vehicle-hours and vehicle-kilometres, and a planning estimate of the
 * cycle time and of the vehicles that keep the headway. One row per group
 * and band with at least one trip, by group (routes in the order of the
 * network, directions 0, 1 and then null; or patterns) and band; no rows
 * for a network without public transport or a date without service.
 *
 * The trips are those whose service runs on the date. A trip belongs to
 * the band in which it leaves its first stop, and to none when that time
 * is in no band. A trip of `frequencies.txt` counts as its departures: one
 * at the start of each of its periods and every headway after it, before
 * the period's end (the table `frequencies` of `transitPatterns()`), each
 * with the running time of the trip.
 *
 * `cycle_time` and `vehicles` are a planning formula, not a schedule. By
 * route and direction, for a route with trips of both directions in the
 * band, the cycle is the median running time of direction 0, plus that of
 * direction 1, plus two layovers, on both rows. Where the other direction
 * is not there (one direction in the band, trips without `direction_id`,
 * or rows that are patterns) it is twice the row's median running time
 * plus two layovers, and `cycle_assumed` is true. `vehicles` is
 * `cycle_time / headway_mean` rounded up, with the row's own headway. With
 * `by: "route_id"` the two directions are in one row, their headways
 * cannot be told apart, and the three are null. For the vehicles the
 * timetable itself needs, see `transitVehicles()`.
 *
 * Where the trips of a route have no GTFS `direction_id`, the default
 * `by` cannot tell its two directions apart: the route has one row per
 * band, with `direction_id` null, that holds the trips of both
 * directions. Its `headway_mean` and `headway_max` are then about half
 * those of each direction, and `vehicles` about twice. A warning
 * (`onWarning`) says once per call how many routes of the result are so;
 * the rows are the same with or without it. For those routes use
 * `by: "pattern"`, whose rows are of one direction, and
 * `transitVehicles()` for the vehicles.
 *
 * The median and the percentiles of running times are taken from the
 * sorted values without interpolation, the mean of the two neighbours
 * where the quantile falls exactly between two values; they are whole or
 * half seconds.
 *
 * ```js
 * const supply = await peabiru.transitSupply(network, {
 *   date: "2019-05-13",
 *   timeBands: [["05:00", "09:00"], ["09:00", "16:00"], ["16:00", "20:00"]],
 * });
 * console.log(supply[0].route_id, supply[0].trips, supply[0].headway_mean, supply[0].vehicles);
 * ```
 */
export declare function transitSupply(network: Network, options: TransitSupplyOptions): Promise<TransitSupplyRow[]>;

/** Options of `transitVehicles()`. */
export interface TransitVehiclesOptions extends InspectOptions {
  /** The date: `"YYYY-MM-DD"` or a Date (its local date). Required. */
  date: string | Date;
  /** Seconds a vehicle needs between reaching a terminal and leaving it on its next trip, when trips are chained (default 0: the fewest vehicles). Blocks of the feed are taken as they are. */
  layover?: number;
  /** Seconds between the times of `in_service` (default 300). */
  resolution?: number;
  /**
   * Metres within which two terminals of a route are one place when trips
   * are chained: stops at most this far apart in a straight line, directly
   * or through other terminals of the route. Default 0: a vehicle only
   * leaves from the stop it arrived at.
   */
  terminalRadius?: number;
}

/** One trip of the day, in its vehicle. */
export interface VehicleBlockRow {
  /** The vehicle, from 1: numbered route by route and, within a route, by first departure. */
  vehicle: number;
  route_id: string;
  /** Of a vehicle that runs a block of the feed (GTFS `block_id`); null for chained trips. */
  block_id: string | null;
  /** That of the template for each departure of a frequency trip. */
  trip_id: string;
  /** As in `transitPatterns()`. */
  pattern: number;
  /** Seconds after midnight of the service day. */
  departure: number;
  arrival: number;
  /** `"<feed>:<stop_id>"`. */
  from_stop_id: string;
  to_stop_id: string;
  /** The position of the trip in its vehicle's day, from 1. */
  order: number;
}

/** The vehicles on a trip at one time. */
export interface VehiclesInServiceRow {
  /** null in the rows of all routes together, which come last. */
  route_id: string | null;
  /** Seconds after midnight: every `resolution` seconds, from the multiple of it at or before the first departure of the day to the last one before the last arrival. */
  time: number;
  /** Trips under way at that time: those that left at or before it and arrive after it. */
  vehicles: number;
}

/** The day of one route, or of all. */
export interface VehiclesSummaryRow {
  /** null in the last row, of all routes together. */
  route_id: string | null;
  trips: number;
  /** Vehicles that run them. */
  vehicles: number;
  /** The most trips under way at once, at any time (not only at those of `in_service`). */
  peak_vehicles: number;
  /** The first time there are that many; null when no trip takes any time. */
  peak_time: number | null;
  /** Hours on trips. */
  vehicle_hours: number;
  /** Hours the vehicles stand between two of their trips. */
  layover_hours: number;
}

/**
 * The vehicles needed to run the timetable of a network on a date, trip
 * by trip: `blocks` (one row per trip of the day, by vehicle and then in
 * the order the vehicle runs them), `in_service` (the vehicles on a trip
 * along the day, per route and for all routes) and `summary` (one row per
 * route with trips on the date and a last one for all). Empty tables for
 * a network without public transport or a date without service.
 *
 * Where the trips of a route have a GTFS `block_id`, a block is one
 * vehicle. The other trips of the route are chained: a vehicle that ends a
 * trip at a stop can run a later trip of the same route that leaves from
 * the same stop (or from a stop within `terminalRadius`), no sooner than
 * `layover` after it arrived. Trips are taken by departure, and each is
 * given the vehicle that has waited longest at its first stop, or a new
 * one. For that way of chaining the number of vehicles is exact: no other
 * assignment of the trips to vehicles that only leave from where they
 * arrived uses fewer.
 *
 * Vehicles are never moved empty from one terminal to another, nor from a
 * route to another, so the count is what the timetable needs without
 * deadheading or interlining: a schedule with either can need fewer. A
 * block of the feed with trips of two routes counts once in each, and a
 * block whose trips overlap in time takes as many vehicles as it needs.
 *
 * Read the count between two numbers. It is an upper bound: with
 * `terminalRadius` 0 a vehicle is only chained where it arrived, and the two
 * directions of a route often end at different stops of one terminal, so a
 * feed without `block_id` can ask for many more vehicles than its operator
 * runs. And `peak_vehicles`, the most vehicles on a trip at one time, is a
 * lower bound that no chaining goes under. The count falls as
 * `terminalRadius` grows, with no value that suits every network: choose it
 * from how far apart the terminals of the routes are, and look at how the
 * count moves around the value chosen.
 * The trips are those whose service runs on the date, and a trip of
 * `frequencies.txt` counts as its departures (chained, whatever its
 * `block_id`), as in `transitSupply()`, whose `vehicles` is a planning
 * formula and not this count.
 *
 * ```js
 * const { blocks, in_service, summary } = await peabiru.transitVehicles(network, { date: "2019-05-13" });
 * const all = summary[summary.length - 1];
 * console.log(all.trips, "trips,", all.vehicles, "vehicles, peak", all.peak_vehicles, "at", all.peak_time);
 * ```
 */
export declare function transitVehicles(network: Network, options: TransitVehiclesOptions): Promise<{
  blocks: VehicleBlockRow[];
  in_service: VehiclesInServiceRow[];
  summary: VehiclesSummaryRow[];
}>;

/**
 * The demand of `assignDemand()`: an object of columns `from_id`, `to_id`
 * and `trips`, or an array of `{from_id, to_id, trips}` objects, one row
 * per pair. The ids are those of the origins and of the destinations
 * (ids that are not strings are converted with `String()`, as the points'
 * are); `trips` are the trips of the pair that leave during the time
 * window, which can be fractional and cannot be negative, missing or
 * infinite. A pair with 0 trips is not routed. An id that is not among
 * the points and a pair that is there more than once are errors.
 */
export type Demand =
  | { from_id: ArrayLike<string | number>; to_id: ArrayLike<string | number>; trips: Numbers }
  | Array<{ from_id: string | number; to_id: string | number; trips: number }>;

/**
 * A table of capacities of `assignDemand()`: an object of columns or an
 * array of row objects with `capacity` (passengers per vehicle, positive
 * and finite) and, per row, `route_id` (as in the feed; with
 * `direction_id` 0 or 1 for one direction, missing for both) or `mode`
 * (`"BUS"`, `"SUBWAY"`, `"RAIL"`, `"TRAM"`, `"FERRY"`, `"CABLE_CAR"`,
 * `"GONDOLA"` or `"FUNICULAR"`; a row of a mode is for both directions),
 * one of the two. Of the rows that fit a trip, the row of its route and
 * direction wins over the row of its route, which wins over the row of
 * its mode; a trip no row fits has no capacity, and its capacity columns
 * are null. A `route_id` the network does not have and a route and
 * direction (or a mode) given twice throw.
 */
export type Capacities =
  | {
      route_id?: ArrayLike<string | number | null>;
      direction_id?: ArrayLike<number | null>;
      mode?: ArrayLike<string | null>;
      capacity: Numbers;
    }
  | Array<{ route_id?: string | number | null; direction_id?: number | null; mode?: string | null; capacity: number }>;

/** Options of `assignDemand()`, with their defaults. */
export interface AssignDemandOptions {
  /**
   * How the trips are chosen: `"shortest"` (default), the fastest trip of
   * each departure minute by the timetable, or `"frequency_share"`, the
   * strategy of least expected time on the lines of the window, the
   * demand shared among the attractive lines of each stop by frequency
   * (see `assignDemand()`).
   */
  method?: string;
  /**
   * For `method: "frequency_share"`: the expected wait for the first
   * vehicle of lines that together pass every `h` minutes is `waitFactor
   * * h` (after the 60 s of every boarding). The default 0.5 is that of
   * vehicles evenly spaced and travellers who reach the stop at any
   * moment; 1 is that of vehicles that come at random. It must be
   * positive, and any value but 0.5 throws with `method: "shortest"`,
   * which reads the waits from the timetable.
   */
  waitFactor?: number;
  /**
   * Whether to add the table `trips`, the load of each trip (default
   * false; see `assignDemand()`). `true` throws with `method:
   * "frequency_share"`, which shares the passengers of a stop among lines
   * by their frequencies and puts none on a given trip.
   */
  byTrip?: boolean;
  /**
   * The capacity of the vehicles, for the load against it (default null,
   * none): passengers per vehicle on every route, or a table of
   * capacities (see `Capacities`). With it, `segments` and `trips` have
   * `capacity` and `load_factor`, and `routes` has `max_load_factor` and
   * its two stops (see `assignDemand()`). It changes no load unless
   * `capacityLimit`.
   */
  capacity?: number | Capacities | null;
  /**
   * Whether `capacity` is a limit (default false; see `assignDemand()`):
   * a traveller who does not fit in a vehicle is left at the stop and
   * waits for a later vehicle or goes another way. `true` throws without
   * `capacity` and with `method: "frequency_share"`, which puts no
   * passenger on a given vehicle. The call then runs on one worker (or
   * inline), whatever `nThreads`: the vehicles are followed in time order
   * over all the demand at once.
   */
  capacityLimit?: boolean;
  /**
   * Public transport and the street mode that reaches it, as `mode` of
   * the routing functions (default `["WALK", "TRANSIT"]`). A street mode
   * alone throws `UnsupportedError`.
   */
  mode?: string | string[];
  /** `"WALK"` (default), `"BICYCLE"` or `"CAR"`: from public transport to the destinations. */
  modeEgress?: string;
  /** The start of the time window. Required. */
  departureDatetime?: DateTime | null;
  /** Minutes of departures, from `departureDatetime` on, over which the trips of each pair are spread (default 60). */
  timeWindow?: number;
  /** Minutes of walking to, from or between stops; `Infinity` (default) means the trip limit. */
  maxWalkTime?: number;
  /** Minutes by bicycle to or from public transport; `Infinity` (default) means the trip limit. */
  maxBikeTime?: number;
  /**
   * Minutes by car to or from public transport; `Infinity` (default) means the trip limit.
   * The way between a point and its street, and the last stretch along that
   * street, can come on top of this limit and of the two before it: a leg to
   * or from a point far from any street may take longer.
   */
  maxCarTime?: number;
  /** The longest trip, in whole minutes (default 120). */
  maxTripDuration?: number;
  /** Walking speed, km/h (default 3.6). */
  walkSpeed?: number;
  /** Cycling speed, km/h (default 12). */
  bikeSpeed?: number;
  /** Most public transport vehicles boarded in a trip (default 3). At most 8 with `method: "frequency_share"`. */
  maxRides?: number;
  /**
   * Highest level of traffic stress a cyclist rides on, 1 to 4 (default 2),
   * the parts of the streets at the origin and the destination included (a
   * part above it is walked).
   */
  maxLts?: number;
  /**
   * On a network with workers, how many of them share out the origins
   * (`method: "shortest"`) or the destinations (`"frequency_share"`) with
   * demand: all of them by default (null or Infinity), else a whole
   * number from 1. The tables do not depend on it: each worker works out
   * the loads of its share, and one adds the shares up in the order a
   * single worker would.
   */
  nThreads?: number | null;
  /** Stops the call, as `signal` of the routing functions. */
  signal?: AbortSignal | null;
  /** Must be a boolean (default false); nothing is printed. */
  verbose?: boolean;
  /** Must be a boolean (default true); no progress is shown. */
  progress?: boolean;
  /** Receives the warnings of the call; by default `console.warn`. */
  onWarning?: WarningHandler;
}

/** The passengers a trip pattern carries between two consecutive stops. */
export interface AssignedSegmentRow {
  /** The pattern, as in `transitPatterns()`. */
  pattern: number;
  route_id: string;
  /** GTFS `direction_id` of the pattern; null without one. */
  direction_id: number | null;
  /** The position in the pattern of the stop the segment starts at, from 1, as in `pattern_stops` of `transitPatterns()`; the segment ends at the next stop. */
  stop_sequence: number;
  /** `"feed:stop_id"`. */
  from_stop_id: string;
  to_stop_id: string;
  /** Passengers on board between the two stops, all the departures of the window together. */
  load: number;
  /** With `capacity`: the passengers the vehicles that carry the load can carry, vehicle capacity times the vehicles (see `assignDemand()`); null where a vehicle has no capacity. */
  capacity?: number | null;
  /** With `capacity`: `load / capacity`. */
  load_factor?: number | null;
  /** With `capacityLimit`: the boardings refused for lack of room at `from_stop_id` (a traveller refused twice counts twice). */
  denied_boardings?: number;
  /** With `capacityLimit`: the travellers refused at `from_stop_id` by vehicles of the pattern, each counted once however many refused it; at most `denied_boardings`. */
  denied_travellers?: number;
}

/** The passengers at a stop. */
export interface AssignedStopRow {
  /** `"feed:stop_id"`. */
  stop_id: string;
  /** Passengers who board a vehicle at the stop. */
  boardings: number;
  /** Passengers who leave a vehicle at the stop. */
  alightings: number;
  /** The boardings that follow another ride, at this stop or after a walk from another. */
  transfers_in: number;
  /** The boardings of the first ride of a trip. */
  first_boardings: number;
  /** With `capacityLimit`: the boardings refused for lack of room at the stop. */
  denied_boardings?: number;
  /** With `capacityLimit`: the travellers refused at the stop, each counted once however many vehicles refused it; a traveller refused at two stops counts at both, and once in the `denied` of `pairs`. */
  denied_travellers?: number;
}

/** The passengers of a route and direction. */
export interface AssignedRouteRow {
  route_id: string;
  /** GTFS `direction_id`; null for the patterns without one. */
  direction_id: number | null;
  /** Passengers who board a vehicle of the route. */
  boardings: number;
  /** Each load times the length of its segment (`shape_dist` of `pattern_stops`); null when a pattern with passengers has no `shape_dist`. */
  passenger_km: number | null;
  /** Passengers times the hours they ride. */
  passenger_hours: number;
  /** The largest load between two consecutive stops, the patterns of the route and direction added up where they run between the same two stops. */
  max_load: number;
  /** The two stops of `max_load`, `"feed:stop_id"`. */
  max_load_from_stop_id: string;
  max_load_to_stop_id: string;
  /** With `capacity`: the largest load factor between two consecutive stops, the loads and capacities of the patterns of the route and direction added up where they run between the same two stops; null without capacity. */
  max_load_factor?: number | null;
  /** The two stops of `max_load_factor`, `"feed:stop_id"`; null without capacity. */
  max_load_factor_from_stop_id?: string | null;
  max_load_factor_to_stop_id?: string | null;
  /** With `capacityLimit`: the boardings the vehicles of the route and direction refused for lack of room. */
  denied_boardings?: number;
  /** With `capacityLimit`: the travellers refused at least once by vehicles of the route and direction, each counted once. */
  denied_travellers?: number;
}

/** What became of the demand of a pair. */
export interface AssignedPairRow {
  from_id: string;
  to_id: string;
  /** The demand of the pair, as given. */
  trips: number;
  /** The trips loaded on public transport. */
  assigned: number;
  /** The trips of the departure minutes whose fastest trip rides no vehicle (the access mode all the way); they load nothing. */
  direct: number;
  /** The trips of the minutes without a trip within the limits. */
  unassigned: number;
  /** Mean door-to-door minutes of the assigned trips; null when none is assigned, as the four after it. */
  travel_time: number | null;
  /** Mean number of vehicles boarded. */
  rides: number | null;
  /** Mean minutes waiting at stops, the first boarding included. */
  wait_time: number | null;
  /** Mean minutes on the streets: to the first stop, between stops and from the last one. */
  walk_time: number | null;
  /** Mean minutes in vehicles; `travel_time` is the sum of the three. */
  ride_time: number | null;
  /** With `capacityLimit`: the trips refused at least once by a full vehicle. */
  denied?: number;
  /** With `capacityLimit`: the trips that, refused, could not then arrive within `maxTripDuration`; part of `assigned`. */
  not_served?: number;
  /** With `capacityLimit`: the mean minutes the trips served took beyond their trip without the limit; null when none is served. */
  extra_time?: number | null;
}

/**
 * The passengers on a trip between two consecutive stops of its pattern
 * (`byTrip`). For a frequency-based trip, on all the vehicles of a period
 * together.
 */
export interface AssignedTripRow {
  /** The pattern, as in `transitPatterns()`. */
  pattern: number;
  route_id: string;
  /** GTFS `direction_id` of the trip, as in `trips` of `transitPatterns()`; null without one. */
  direction_id: number | null;
  /** GTFS `trip_id`, as in `transitPatterns()`: a trip is named by `pattern` and `trip_id` together. */
  trip_id: string;
  /** For a frequency-based trip, the start of the period, seconds after midnight (`start` in `frequencies` of `transitPatterns()`); null for a trip of the timetable. */
  frequency_start: number | null;
  /** The position in the pattern of the stop the segment starts at, from 1. */
  stop_sequence: number;
  /** `"feed:stop_id"`. */
  from_stop_id: string;
  to_stop_id: string;
  /** When the trip leaves `from_stop_id`, as `departure` in `stop_times` of `transitPatterns()`: seconds after midnight of the service day or, for a frequency-based trip, after the start of each vehicle. */
  departure: number;
  /** Passengers on board between the two stops. */
  load: number;
  /** With `capacity`: the capacity of the vehicle of a trip of the timetable or, for a period of a frequency-based trip, vehicle capacity times the vehicles of the period from the first to the last that carry passengers on the segment; null for a trip without capacity. */
  capacity?: number | null;
  /** With `capacity`: `load / capacity`. */
  load_factor?: number | null;
  /** With `capacityLimit`: the boardings the trip refused for lack of room at `from_stop_id`. */
  denied_boardings?: number;
  /** With `capacityLimit`: the travellers the trip (the vehicles of the period) refused at `from_stop_id`, each counted once. */
  denied_travellers?: number;
}

/** The result of `assignDemand()`. */
export interface DemandAssignment {
  /** One row per trip pattern and pair of consecutive stops of it with passengers, by pattern and position. */
  segments: AssignedSegmentRow[];
  /** One row per stop where someone boards or alights, in the order of the stops of the network. */
  stops: AssignedStopRow[];
  /** One row per route and direction with boardings, routes in the order of the network. */
  routes: AssignedRouteRow[];
  /** One row per row of the demand, in its order. */
  pairs: AssignedPairRow[];
  /**
   * With `byTrip`: one row per trip and pair of consecutive stops of its
   * pattern with passengers, by pattern, trip (in the order of `trips` of
   * `transitPatterns()`), period and position. Absent without `byTrip`.
   */
  trips?: AssignedTripRow[];
}

/**
 * Loads a table of demand on the public transport network: the passengers
 * each trip pattern carries between consecutive stops, the boardings,
 * alightings and transfers at each stop, totals per route, and what
 * became of the demand of each pair. Passengers are in the unit of
 * `trips` (trips in the time window).
 *
 * There are two methods. With `method: "shortest"`, the default, the
 * trips of a pair are spread evenly over the departure minutes of the
 * time window, and the trips of a minute all take the fastest trip that
 * leaves at that minute, the one `expandedTravelTimeMatrix()` reports for
 * it. This is an all-or-nothing assignment per departure minute: vehicles
 * have no capacity in where the demand goes (`capacity` reports where the
 * loads exceed what they carry, without moving anyone; with
 * `capacityLimit: true` those who do not fit are left at the stop and go
 * on by a later vehicle or another way), travel times do not change with
 * the loads (no crowding beyond those waits), and the passengers of a pair are not
 * divided among lines that would serve them about as well (two lines
 * share the demand of a pair only as far as each is the fastest at some
 * departure minute). A trip that takes as long by the access mode alone
 * as by public transport counts as `direct`.
 *
 * On a network with frequency-based trips (`frequencies.txt`) there are no
 * random draws, so no seed: a vehicle of such a trip is boarded after its
 * expected wait, half a headway, as `tripOptions()` boards it.
 *
 * With `method: "frequency_share"` the service of the time window is read
 * as lines with frequencies, and a traveller follows a strategy instead
 * of a trip (Spiess and Florian, 1989):
 *
 * - each trip pattern with departures in the time window is a line. Its
 *   frequency is the number of its trips that leave their first stop in
 *   the window (as `transitSupply()` counts them) over the length of the
 *   window, and its times between stops are the means of those of these
 *   trips. A trip of `frequencies.txt` counts, for each of its periods,
 *   the part of the period inside the window over its headway. A pattern
 *   without departures in the window is not there;
 * - at a stop, a traveller boards the first vehicle to come of a set of
 *   attractive lines: the set that makes the expected time to the
 *   destination least. The line with the shortest time from the stop is
 *   always in it; another is when riding it takes less than the expected
 *   time, wait included, of the better ones together. The wait is 60 s,
 *   as at every boarding of the other method, plus `waitFactor` times the
 *   headway of the lines of the set together; with the default 0.5, half
 *   of it, the wait with which the other method boards a frequency-based
 *   trip. The passengers at the stop are shared among the lines of the
 *   set in proportion to their frequencies;
 * - the streets are those of the other method, within the same limits:
 *   `mode` from the origin to one stop (the one of least expected time),
 *   a walk from a stop to another between two rides, `modeEgress` from
 *   the last stop, and at most `maxRides` rides;
 * - all the trips of a pair follow one strategy, so a pair is `assigned`
 *   whole, or `direct` when the access mode all the way takes no longer
 *   than the expected time of the best strategy, or `unassigned` when
 *   neither is within `maxTripDuration`, which limits the expected time.
 *   The times and rides of `pairs` are the expected values of the
 *   strategy.
 *
 * Each destination is worked out once for all its origins, so with this
 * method the time grows with the number of destinations with demand.
 *
 * The departure times within the window play no part, only how many
 * departures there are. `"shortest"` suits a service with few departures,
 * which travellers look up before leaving, and transfers that are timed:
 * it loads each departure minute on the trip the timetable gives.
 * `"frequency_share"` suits frequent lines that run in parallel, where
 * travellers go to the stop and take what comes first: it shares the
 * demand among them, where `"shortest"` shares it only as far as each
 * line is the fastest at some minute. A line with two departures in an
 * hour is for it a line every 30 minutes, and a connection that the
 * timetable holds is a wait of half a headway like any other. Neither
 * method moves passengers for crowding; only `capacityLimit: true`
 * (method `"shortest"`) moves those who do not fit in a vehicle.
 *
 * Reference: Spiess, H. and Florian, M. (1989). Optimal strategies: a new
 * assignment model for transit networks. Transportation Research Part B:
 * Methodological, 23(2), 83-102.
 * https://doi.org/10.1016/0191-2615(89)90034-9
 *
 * The tables add up: for each pair, `assigned + direct + unassigned` is
 * its `trips`; the `first_boardings` of all stops are the `assigned` of
 * all pairs; the boardings of the stops, of the routes and the alightings
 * have the same total; and along a pattern the load after a stop is the
 * load before it plus the passengers who board that pattern there less
 * those who alight (sums of floating-point numbers: to about 1e-9 of the
 * totals). The segments join to `pattern_stops` of `transitPatterns()` by
 * `pattern` and `stop_sequence`.
 *
 * Each origin is searched once for all its destinations, so the time
 * grows with the number of origins with demand rather than with the
 * number of pairs. Points without demand cost nothing; the demand of a
 * point with missing coordinates is unassigned. On a network with
 * workers, the origins (or, with `"frequency_share"`, the destinations)
 * are shared out among them, and the tables are the same as on one.
 *
 * With `byTrip: true` (method `"shortest"` only) the result has a fifth
 * table, `trips`: the passengers on each trip between consecutive stops,
 * to see which vehicle runs full and not only which line. A trip of the
 * timetable is one vehicle. A frequency-based trip is a template that
 * vehicles repeat during each period of `frequencies.txt`, and the search
 * boards it at an expected time rather than on a given vehicle: its rows
 * are per period (`frequency_start`), all the vehicles of the period that
 * the trips of the window ride together, and the load per vehicle is not
 * known. A ride is put on the first trip of its pattern (and period) that
 * runs on the date with its times, as the ride details of
 * `detailedItineraries()` name it. Summed over the trips, the loads are
 * those of `segments` (to about 1e-9); the other tables are the same with
 * and without `byTrip`.
 *
 * With `capacity`, where the demand goes does not change: the loads are
 * what travellers would choose with room for all, and a `load_factor`
 * above 1 says where they would not fit. Nobody is left at the stop, sent
 * to another line or slowed down (unless `capacityLimit: true`, below).
 * The rows of `segments` and `trips` gain
 * `capacity` (the passengers that the vehicles carrying the load can
 * carry) and `load_factor` (`load / capacity`), and those of `routes`
 * gain `max_load_factor` (the largest, over the pairs of consecutive
 * stops of the route and direction, of the load of its patterns there
 * over their capacity there), `max_load_factor_from_stop_id` and
 * `max_load_factor_to_stop_id`; they are null for a route without a
 * capacity, and so for a segment whose vehicles include one without.
 * `stops`, `pairs` and the other fields do not change. The capacity of a
 * row is the vehicle capacity times the vehicles the load is spread over:
 *
 * - with `method: "shortest"`, on a segment, the vehicles of the pattern
 *   that leave its first stop between the first and the last vehicle with
 *   passengers there, those in between without passengers included. A row
 *   of `trips` of the timetable is one vehicle. The vehicles of a period
 *   of a frequency-based trip are one per headway from the start of the
 *   period, and a passenger boarded at an expected time is on the vehicle
 *   of the headway its departure falls in: the period counts its vehicles
 *   from the first to the last with passengers there, those in between
 *   included, a whole number (the same with `capacityLimit`). With
 *   `capacity` the trips are followed as with
 *   `byTrip: true`, which takes a little more time and memory;
 * - with `method: "frequency_share"`, on every segment of a pattern, its
 *   departures in the window as its frequency counts them.
 *
 * With `capacityLimit: true` (method `"shortest"`) the capacity is a limit:
 * a vehicle takes no more than its capacity, and the others are left at the
 * stop. The trips are first loaded as without the limit; the vehicles are
 * then followed in time order. At each departure from a stop, the
 * passengers on board keep their places, and the room left goes to those
 * who want to board in the order they reached the stop (those who reached
 * it at the same time share it in proportion to their number). Those left
 * behind go on from that stop at that time by the fastest trip the
 * timetable then offers, never on a vehicle that refused them: a later
 * vehicle of the same line, another line (a walk to another stop included),
 * or a walk to the destination, with at most `maxRides` vehicles in the
 * whole trip. They do not foresee crowding and can be refused again; those
 * who cannot arrive within `maxTripDuration` of their departure are
 * `not_served` (the rides they made stay in the loads). A trip of the
 * timetable is one vehicle; the vehicles of a period of a frequency-based
 * trip are counted one per headway from the start of the period, a
 * passenger boarded at an expected time is on the vehicle of the headway
 * its departure falls in (as `capacity` counts them), and there a boarding
 * is decided at its own time, when the vehicle has room on every segment of
 * the ride. Vehicles without a capacity take everyone. The rows of
 * `segments`, `stops`, `routes` and `trips` gain `denied_boardings`, the
 * boardings refused for lack of room (a traveller refused twice counts
 * twice), and `denied_travellers`, the travellers refused there, each
 * counted once however many vehicles refused it (at the boarding of the
 * segment, at the stop, by the vehicles of the route and direction, by the
 * trip or period at `from_stop_id`); a traveller refused at two stops
 * counts at both stops and once in `pairs`. Those of `pairs` gain `denied` (the trips refused at least once), `not_served` and
 * `extra_time` (the mean minutes the trips served took beyond their trip
 * without the limit); the five times of `pairs` are then means over the
 * trips served, as travelled. Every boarding comes after the moment it is
 * decided, so one pass in time order gives the result. When nobody is
 * refused, the tables are those without the limit with the new fields at
 * 0; otherwise they are added up again one departure
 * minute at a time, so the loads of the pairs never refused can differ from
 * those without the limit in the last digits. The call runs on one worker
 * (or inline), whatever `nThreads`.
 *
 * ```js
 * const demand = [
 *   { from_id: "a", to_id: "c", trips: 120 },
 *   { from_id: "b", to_id: "c", trips: 45.5 },
 *   { from_id: "c", to_id: "a", trips: 80 },
 * ];
 * const loads = await peabiru.assignDemand(network, demand, points, points, {
 *   departureDatetime: "2019-05-13 14:00:00", timeWindow: 30,
 * });
 * for (const p of loads.pairs) console.log(p.from_id, p.to_id, p.trips, p.assigned, p.direct, p.unassigned);
 * for (const r of loads.routes) console.log(r.route_id, r.direction_id, r.boardings, r.max_load);
 *
 * // the same demand shared among the attractive lines by frequency
 * const shared = await peabiru.assignDemand(network, demand, points, points, {
 *   method: "frequency_share", departureDatetime: "2019-05-13 14:00:00", timeWindow: 30,
 * });
 *
 * // the load of each trip: the fullest between two stops
 * const byTrip = await peabiru.assignDemand(network, demand, points, points, {
 *   departureDatetime: "2019-05-13 14:00:00", timeWindow: 30, byTrip: true,
 * });
 * const fullest = [...byTrip.trips].sort((a, b) => b.load - a.load).slice(0, 5);
 *
 * // the load against vehicles of 80 passengers: the fullest segments
 * const loaded = await peabiru.assignDemand(network, demand, points, points, {
 *   departureDatetime: "2019-05-13 14:00:00", timeWindow: 30, capacity: 80,
 * });
 * const crowded = [...loaded.segments].sort((a, b) => b.load_factor - a.load_factor).slice(0, 5);
 *
 * // the capacity as a limit: where travellers were left behind
 * const limited = await peabiru.assignDemand(network, demand, points, points, {
 *   departureDatetime: "2019-05-13 14:00:00", timeWindow: 30, capacity: 80, capacityLimit: true,
 * });
 * const leftBehind = limited.stops.filter((s) => s.denied_boardings > 0);
 * ```
 */
export declare function assignDemand(
  network: Network,
  demand: Demand,
  origins: Points,
  destinations: Points,
  options: AssignDemandOptions,
): Promise<DemandAssignment>;

/** A new stop of `"add_stops"`. */
export interface NewStop {
  /** The id of the stop, taken as written. It must not be one the network has (those are `"feed:stop_id"`, as in `transitPatterns()`). */
  stopId: string;
  /** Latitude, WGS 84. */
  lat: number;
  /** Longitude, WGS 84. */
  lon: number;
  /** The name of the stop. */
  stopName?: string | null;
}

/** One period of the day of a new route, with its headway. */
export interface HeadwayPeriod {
  /** A time of day, `"HH:MM"` or `"HH:MM:SS"` (hours can pass 24): the first departure of the period. */
  start: string;
  /** A time of day: the period is for departures before it. */
  end: string;
  /** Seconds between departures, a whole number above 0. */
  headway: number;
}

/**
 * One change to the public transport of a network, for
 * `applyTransitScenario()`: a plain object. `type` says what changes and
 * `routeId` on which routes; `directionId`, `pattern`, `tripId` and the
 * time of day from `start` to `end` narrow the trips down, one after the
 * other.
 *
 * A scheduled trip is in the period from `start` to `end` when it leaves
 * its first stop in it. Of a trip of `frequencies.txt`, the part of its
 * periods inside it is: an entry from 06:00 to 10:00 with `start: "07:00"`
 * and `end: "09:00"` is changed from 07:00 to 09:00 and stays as it was
 * before and after. The trips are those of every service of the feed:
 * weekdays, Saturdays and Sundays alike.
 *
 * `"scale_frequency"` multiplies the departures by `factor`. For trips of
 * `frequencies.txt` the headway of each period is divided by `factor` and
 * rounded to the second (halves up, at least 1 second). Scheduled trips
 * are taken group by group, the selected trips of one pattern and one
 * service in order of departure: a group of n trips becomes one of
 * m = round(n * factor) trips (halves up, at least 1; a group of a single
 * trip is left as it is). The first and the last departure of the group
 * stay, and the new departures in between are spread along the old ones:
 * new trip j (from 0) stands at position j * (n - 1) / (m - 1) of the old
 * sequence, and leaves at the time in that proportion between the two old
 * departures around it (to the second, halves up); with m = 1 the single
 * trip stands in the middle. Where the old trips were evenly spaced so
 * are the new ones, and where they were denser (a peak) the new ones are
 * denser too. Each new trip runs with the times between stops of the old
 * trip nearest to it in departure time (the earlier of two equally near).
 * Of the new trips that follow the same old trip, the nearest to it keeps
 * its `trip_id` and `block_id`; the others are named `"[trip_id]:s1"`,
 * `"[trip_id]:s2"`, ... and have no block. A factor of 1 changes nothing.
 * Trips come in whole numbers, group by group, so the departures of a
 * route are multiplied by about `factor`, not exactly (a group of four
 * trips gains none with a factor of 1.1): `transitScenarioSummary()` gives
 * the trips before and after.
 *
 * `"remove_trips"` takes the selected scheduled trips out; of a trip of
 * `frequencies.txt`, the selected part of its periods, and the trip when
 * no period is left. A pattern left without trips stays in the tables of
 * `transitPatterns()` (with `n_trips` 0 and `direction_id` null), so that
 * the pattern numbers of the scenario are those of the network it came
 * from.
 *
 * `"adjust_speed"` divides the running time of the selected trips by
 * `factor`: the time from the departure from the first stop of the stretch
 * to the arrival at each stop after it, rounded to the second (halves up).
 * The time a trip stands at each stop and its departure from the first
 * stop are kept, so every stop after the start of the stretch is reached
 * earlier (`factor` above 1) or later. Without `fromStopId` and
 * `toStopId` the stretch is the whole trip. With them it goes from the
 * first time the pattern calls at `fromStopId` to the next time it calls
 * at `toStopId`, and the stops after the stretch are shifted by the time
 * gained or lost in it; patterns that do not call at the two stops in that
 * order are not selected. A trip of `frequencies.txt` whose periods are
 * only in part inside `start` and `end` is split in two: the trip itself
 * keeps the periods outside, with the old times, and a trip named
 * `"[trip_id]:a1"` has the periods inside, with the new ones.
 *
 * `"add_stops"` adds the stops of `stops` (and takes no other key). They
 * are linked to the streets as the stops of a GTFS feed are when a
 * network is built (to the nearest street that can be walked, within
 * 1.6 km), after the stops the network has and in the order given, and
 * the transfers and the walking times around them are found as in a
 * build. A stop that cannot be linked is an error that names it. The
 * stops have no service until a route calls at them: give `"add_stops"`
 * before the `"add_route"` or `"reroute"` that uses them, in the same
 * list or in an earlier scenario. The network of the scenario has its own
 * copy of the streets, so applying it takes longer and more memory than
 * the other modifications. New stops cannot be added to a network built
 * with elevation (a `.tif` file).
 *
 * `"add_route"` adds one pattern of a new route, `routeId` (one id, which
 * must not be a route of the network), that calls at `stops` in order: a
 * trip that leaves the first stop every `headway` seconds in each period
 * of `headways`, as an entry of `frequencies.txt` with `exact_times = 0`
 * (the routing functions take the departures as unknown within the
 * headway). For the way back, give a second `"add_route"` with the same
 * `routeId`, the stops in the other order and the other `directionId`
 * (both with `directionId`, the same `mode` and `routeShortName`). The
 * trip runs on the days of `serviceId`, a service of the network; by
 * default every day from the first to the last date on which the network
 * has service, on a service named `"peabiru:every_day"` that the scenario
 * adds (`checkTransitAvailability()` then shows service on every one of
 * those days). The time of each stretch between two stops is given in
 * `times` (seconds), or comes from `speed`: the length of the shortest
 * way between the two stops along the streets that cars may use (one-way
 * streets respected, turn restrictions not), at `speed` km/h, rounded to
 * the second and at least 1 second; two stops without such a way between
 * them are an error that names them. The trip stands `dwell` seconds at
 * each stop but the first and the last. The route is drawn along the same
 * ways on the streets (with `times`, where there is no way between two
 * stops, along a straight line), so that `transitNetworkToSf()`, the
 * geometries of `detailedItineraries()` and the distances of
 * `transitPatterns()`, `transitSupply()` and `assignDemand()` work as for
 * a route of a feed. Passengers can board and leave at every stop. The
 * route has the agency of the routes that call at its stops when they
 * share one.
 *
 * `"reroute"` sends the selected trips another way between two of their
 * stops. From the first call of a trip at `fromStopId` to its next call
 * at `toStopId`, the stops in between are replaced by those of `via`
 * (none, by default: the trips go from one to the other without
 * stopping); patterns that do not call at the two stops in that order are
 * not selected. The times up to the departure from `fromStopId` are kept;
 * the new stretches take `times` or the time `speed` gives (as for
 * `"add_route"`), with `dwell` seconds at each stop of `via`; and the
 * times from `toStopId` on are shifted by what was gained or lost, with
 * the time the trip stood there kept. The trips move to a new pattern of
 * the route, added after the patterns the network has (or to the pattern
 * of the route that has those stops already). The old pattern stays, with
 * the trips that were not selected: those of other times of day keep the
 * old way. A trip of `frequencies.txt` whose periods are only in part
 * inside `start` and `end` is split in two: the trip itself keeps the
 * periods outside on the old way, and a trip named `"[trip_id]:r1"` has
 * the periods inside on the new one. The new pattern is drawn along the
 * old line up to `fromStopId` and after `toStopId`, and along the streets
 * in between.
 *
 * The keys of the scenario file of the command line (`route_id`,
 * `direction_id`, `trip_id`, `from_stop_id`, `to_stop_id`) are accepted
 * too, so that such a file, read with `JSON.parse`, is a list of
 * modifications as it is (`TransitScenarioFileModification`); the two
 * spellings of a key in one object are an error.
 */
export interface TransitModification {
  /** What changes. */
  type: "scale_frequency" | "remove_trips" | "adjust_speed" | "add_stops" | "add_route" | "reroute";
  /** The GTFS `route_id` of the routes (as in `transitPatterns()`). An id that two feeds share names the routes of both. For `"add_route"`, the id of the new route, a string. Not for `"add_stops"`. */
  routeId?: string | string[];
  /**
   * A positive number. For `"scale_frequency"`, what the number of
   * departures is multiplied by (2: twice the departures, half the
   * headway); for `"adjust_speed"`, what the speed is multiplied by (1.2:
   * 20% faster). Not for `"remove_trips"`.
   */
  factor?: number;
  /** Only the trips with this GTFS `direction_id`. */
  directionId?: 0 | 1;
  /** Only the trips of these patterns (numbered from 0, as in `transitPatterns()`), which must be patterns of the routes. */
  pattern?: number | number[];
  /** Only the trips with these GTFS `trip_id`s, as in the feed. */
  tripId?: string | string[];
  /** A time of day, `"HH:MM"` or `"HH:MM:SS"` (hours can pass 24): the modification is for trips from it on. */
  start?: string;
  /** A time of day: the modification is for trips before it. */
  end?: string;
  /** For `"adjust_speed"` and `"reroute"`: the stop (as `"feed:stop_id"`, the `stop_id` of `transitPatterns()`) where the stretch with the new speed, or the new way, starts. With `toStopId`. */
  fromStopId?: string;
  /** For `"adjust_speed"` and `"reroute"`: the stop where the stretch ends. */
  toStopId?: string;
  /** For `"add_stops"`: the new stops. For `"add_route"`: the ids of the stops the route calls at, in order, at least two (stops of the network, or added by `"add_stops"`). */
  stops?: NewStop[] | string[];
  /** For `"add_route"`: the periods of the day and their headways. They must not overlap. */
  headways?: HeadwayPeriod[];
  /** For `"add_route"` and `"reroute"`: km/h along the streets between the stops. Give `speed` or `times`. */
  speed?: number;
  /** For `"add_route"` and `"reroute"`: the seconds of each stretch between two stops in a row (whole numbers above 0); one fewer than the `stops` of a new route, one more than the stops of `via`. */
  times?: number[];
  /** For `"add_route"` and `"reroute"`: seconds the trips stand at each stop in between (0 by default). */
  dwell?: number;
  /** For `"add_route"`: `"BUS"` (the default), `"TRAM"`, `"SUBWAY"`, `"RAIL"`, `"FERRY"`, `"CABLE_CAR"`, `"GONDOLA"` or `"FUNICULAR"`. */
  mode?: string;
  /** For `"add_route"`: the short name of the route. */
  routeShortName?: string;
  /** For `"add_route"`: the GTFS `service_id` of a service of the network (as in the trips of `transitPatterns()`). Every day by default. */
  serviceId?: string;
  /** For `"reroute"`: the ids of the stops the trips call at between `fromStopId` and `toStopId`, in order (none by default). */
  via?: string[];
}

/**
 * A `TransitModification` with its keys as the scenario file of the
 * command line (`peabiru --transit-scenario FILE.json`) spells them:
 * `route_id` for `routeId`, `direction_id` for `directionId`, `trip_id`
 * for `tripId`, `from_stop_id` for `fromStopId`, `to_stop_id` for
 * `toStopId`, `route_short_name` for `routeShortName`, `service_id` for
 * `serviceId`, and `stop_id` and `stop_name` in a new stop; the other
 * keys are the same, and so are the values.
 */
export interface TransitScenarioFileModification {
  /** What changes. */
  type: "scale_frequency" | "remove_trips" | "adjust_speed" | "add_stops" | "add_route" | "reroute";
  /** As `routeId`. */
  route_id?: string | string[];
  /** As in `TransitModification`. */
  factor?: number;
  /** As `directionId`. */
  direction_id?: 0 | 1;
  /** As in `TransitModification`. */
  pattern?: number | number[];
  /** As `tripId`. */
  trip_id?: string | string[];
  /** As in `TransitModification`. */
  start?: string;
  /** As in `TransitModification`. */
  end?: string;
  /** As `fromStopId`. */
  from_stop_id?: string;
  /** As `toStopId`. */
  to_stop_id?: string;
  /** As `stops`; a new stop may have `stop_id` and `stop_name` for `stopId` and `stopName`. */
  stops?: Array<NewStop | { stop_id: string; lat: number; lon: number; stop_name?: string }> | string[];
  /** As in `TransitModification`. */
  headways?: HeadwayPeriod[];
  /** As in `TransitModification`. */
  speed?: number;
  /** As in `TransitModification`. */
  times?: number[];
  /** As in `TransitModification`. */
  dwell?: number;
  /** As in `TransitModification`. */
  mode?: string;
  /** As `routeShortName`. */
  route_short_name?: string;
  /** As `serviceId`. */
  service_id?: string;
  /** As in `TransitModification`. */
  via?: string[];
}

/** What one modification of a scenario did. */
export interface TransitScenarioSummaryRow {
  /** Its position, from 1, along every scenario that led to the network. */
  modification: number;
  /** `"scale_frequency"`, `"remove_trips"`, `"adjust_speed"`, `"add_stops"`, `"add_route"` or `"reroute"`. */
  type: string;
  /** The routes, separated by `|` (empty for `"add_stops"`). */
  route_id: string;
  /** null for the types that take none. */
  factor: number | null;
  /** Patterns with selected trips; for `"add_route"`, the pattern added (1). */
  patterns: number;
  /** Stops added to the network (`"add_stops"`). */
  stops_added: number;
  /** Scheduled trips selected. */
  trips_before: number;
  /** The trips in their place afterwards (for `"reroute"`, the same trips, on their new way). */
  trips_after: number;
  /** Departures of the selected parts of the periods of trips of `frequencies.txt` (one at the start of each period and every headway after it, before its end). */
  departures_before: number;
  /** Departures of the periods in their place afterwards (for `"add_route"`, the departures of the new route). */
  departures_after: number;
}

/**
 * Apply a public transport scenario: resolves to a new network,
 * `network` changed by the modifications, one after the other (each one
 * sees the network the ones before it left). The new network is used
 * like any other, by every function, and `network` stays as it was, so
 * results before and after are two calls with two networks. Each of the
 * two is freed on its own (`free()`).
 *
 * On a network that routes on the calling thread, what the two networks
 * hold in common in memory depends on the scenario. With changes to the
 * timetable alone (`"scale_frequency"`, `"remove_trips"`,
 * `"adjust_speed"`) it is the streets, the stops and the walking times
 * between them, and only the timetables of the patterns that change are
 * copied: a scenario takes a fraction of a second and little memory. With
 * new routes or trips sent another way (`"add_route"`, `"reroute"`) the
 * transfers between stops are found again for the new network. With new
 * stops (`"add_stops"`) the new network has its own copy of the streets,
 * with the new stops linked to them, and of the walking times from the
 * stops. On a network with workers the new network has as many workers
 * of its own, each with its copy of the whole network, as `loadNetwork()`
 * would give.
 *
 * Patterns keep their numbers, stops and lines, and new stops and
 * patterns come after the ones the network has, so the tables of
 * `transitPatterns()` and `transitSupply()` of the two networks can be
 * compared row by row. The results are those of a network built from GTFS
 * feeds with the same changes written into them, except for what a build
 * takes from the order of the trips (the pattern numbers, the order of
 * the routes, and the line of a pattern, drawn along the shape of its
 * first trip).
 *
 * Rejects when a modification cannot be applied, naming it by its
 * position (from 1) and saying why: an id that names no route, pattern,
 * trip or stop of the network, a selection that holds no trip (and at
 * which step it became empty), a new stop that cannot be linked to the
 * streets, a new route whose id the network has, two stops without a way
 * along the streets between them for a `speed`. A scenario can be applied
 * to a scenario, and is kept by `toBytes()`.
 *
 * ```js
 * const scenario = await peabiru.applyTransitScenario(network, [
 *   { type: "scale_frequency", routeId: "CPTM L07", factor: 2, start: "06:00", end: "10:00" },
 *   { type: "adjust_speed", routeId: "CPTM L10", factor: 1.2 },
 *   { type: "remove_trips", routeId: "CPTM L11", directionId: 1 },
 * ]);
 * console.table(await peabiru.transitScenarioSummary(scenario));
 * scenario.free();
 * ```
 */
export declare function applyTransitScenario(
  network: Network,
  modifications:
    | TransitModification
    | TransitScenarioFileModification
    | (TransitModification | TransitScenarioFileModification)[],
  options?: InspectOptions,
): Promise<Network>;

/**
 * What each modification of the scenarios a network came from did: one
 * row per modification, in the order they were applied; no rows for a
 * network as built. The counts are over every service of the feeds, not
 * those of one date: for a date, compare `transitSupply()` of the two
 * networks.
 *
 * ```js
 * const faster = await peabiru.applyTransitScenario(network, { type: "adjust_speed", routeId: "CPTM L07", factor: 1.2 });
 * const [row] = await peabiru.transitScenarioSummary(faster);
 * console.log(row.type, row.route_id, row.patterns, "patterns");
 * console.log((await peabiru.transitScenarioSummary(network)).length, "rows for the network as built");
 * faster.free();
 * ```
 */
export declare function transitScenarioSummary(network: Network, options?: InspectOptions): Promise<TransitScenarioSummaryRow[]>;

/** Options of `checkTransitAvailability()`: none (discovery), `dates`, or `startDate` and `endDate`. */
export interface TransitAvailabilityOptions {
  /** Dates to check: `"YYYY-MM-DD"` strings or Dates (their local date). */
  dates?: string | Date | Array<string | Date>;
  /** The first date of a range to check. */
  startDate?: string | Date;
  /** The last date of a range to check. */
  endDate?: string | Date;
  /** Aborts the call. */
  signal?: AbortSignal;
}

/** Services active on each date. */
export interface TransitAvailabilityTable {
  /** `"YYYY-MM-DD"`. */
  date: string[];
  total_services: Int32Array;
  active_services: Int32Array;
  /** `active_services / total_services`, 0 without services. */
  pct_active: Float64Array;
}

/**
 * The services active on dates: the given `dates`, every date from
 * `startDate` to `endDate`, or, with no date option, the dates on which
 * some trip runs, found from the network (ascending). `total_services`
 * counts every service, used by trips or not.
 *
 * ```js
 * const week = await peabiru.checkTransitAvailability(network, { startDate: "2019-05-12", endDate: "2019-05-18" });
 * console.log(week.date, week.active_services);
 * ```
 */
export declare function checkTransitAvailability(network: Network, options?: TransitAvailabilityOptions): Promise<TransitAvailabilityTable>;

/** The errors gtfs-lib reports in GTFS feeds: one row per error. */
export interface GtfsErrorsTable {
  /** The table, without `.txt`. */
  file: (string | null)[];
  /** The record, the header being line 1; 0 for a whole table. */
  line: Int32Array;
  /** gtfs-lib's error class, such as `"DuplicateKeyError"`. */
  type: string[];
  field: (string | null)[];
  /** The key concerned, for duplicate keys and suspect stop locations. */
  id: (string | null)[];
  /** `"HIGH"` (`buildNetwork()` refuses the feed), `"MEDIUM"`, `"LOW"` or `"UNKNOWN"`. */
  priority: string[];
}

/**
 * The errors the validator gtfs-lib (Conveyal) reports when it loads GTFS
 * feeds, one row per error, feed by feed in the order gtfs-lib finds them.
 * A Network does not keep its feeds: pass them as `buildNetwork()` takes
 * them (an array of `{name, data}`, or an object with a `gtfs` array).
 * Loads the module first if needed. Rejects with an Error naming the cause
 * for a feed on which gtfs-lib fails instead, and for a `locations.geojson`
 * (GTFS-Flex zones) that is not in UTF-8. GTFS-Flex zones and location
 * groups are read as gtfs-lib reads them, for its errors; on-demand trips
 * are not routed.
 *
 * ```js
 * const errors = await peabiru.getGtfsErrors(gtfs);
 * console.log(errors.type.length, "errors:", [...new Set(errors.type)]);
 * ```
 *
 * The rows come in a fixed order.
 */
export declare function getGtfsErrors(feeds: GtfsFeed[] | { gtfs: GtfsFeed[] }): Promise<GtfsErrorsTable>;
