// peabiru: multimodal routing on OpenStreetMap and GTFS networks, in
// WebAssembly.
//
// The functions mirror the Python and R packages of peabiru: the same
// arguments (in camelCase), the same defaults, the same checks and the
// same results. The argument checks, the trip limits
// and the assembly of the result columns live here; the routing runs in
// the Rust core, compiled to WebAssembly (pkg/peabiru_bg.wasm), on the
// calling thread or in a pool of workers (lib/worker.js), each with its
// own copy of the network, that share out the origins of a call.

import wasmInit, {
  initSync as initSyncRaw,
  Network as RawNetwork,
  accessibility as rawAccessibility,
  core_version as rawCoreVersion,
  expanded as rawExpanded,
  fare_check as rawFareCheck,
  fare_read as rawFareRead,
  fare_setup as rawFareSetup,
  fare_write as rawFareWrite,
  allocate_budget as rawAllocateBudget,
  apply_transit_scenario as rawApplyTransitScenario,
  distance_pairs as rawDistancePairs,
  driving_directions as rawDrivingDirections,
  match_trace as rawMatchTrace,
  read_traces as rawReadTraces,
  trace_ids as rawTraceIds,
  floating_catchment as rawFloatingCatchment,
  locate_facilities as rawLocateFacilities,
  pareto as rawPareto,
  find_snap as rawFindSnap,
  gtfs_errors as rawGtfsErrors,
  isochrone_lines as rawIsochroneLines,
  itineraries as rawItineraries,
  itinerary_warnings as rawItineraryWarnings,
  expected_wait_note as rawExpectedWaitNote,
  isochrone_polygons as rawIsochronePolygons,
  street_bbox as rawStreetBbox,
  street_edge_attributes as rawStreetEdgeAttributes,
  street_edges as rawStreetEdges,
  street_ttm as rawStreetTtm,
  street_vertices as rawStreetVertices,
  assign_demand as rawAssignDemand,
  transit_patterns as rawTransitPatterns,
  transit_routes as rawTransitRoutes,
  transit_scenario_summary as rawTransitScenarioSummary,
  transit_service_dates as rawTransitServiceDates,
  transit_stops as rawTransitStops,
  transit_supply as rawTransitSupply,
  transit_ttm as rawTransitTtm,
  transit_vehicles as rawTransitVehicles,
  trip_options_js as rawTripOptions,
} from "../pkg/peabiru.js";

const RAW = {
  street_ttm: rawStreetTtm,
  transit_ttm: rawTransitTtm,
  accessibility: rawAccessibility,
  expanded: rawExpanded,
  assign_demand: rawAssignDemand,
  itineraries: rawItineraries,
  driving_directions: rawDrivingDirections,
  match_trace: rawMatchTrace,
  trip_options: rawTripOptions,
  isochrone_polygons: rawIsochronePolygons,
  street_edges: rawStreetEdges,
  availability: (raw, date) => raw.transit_availability(date),
  find_snap: rawFindSnap,
  street_bbox: rawStreetBbox,
  street_edge_attributes: rawStreetEdgeAttributes,
  street_vertices: rawStreetVertices,
  transit_stops: rawTransitStops,
  transit_routes: rawTransitRoutes,
  transit_patterns: rawTransitPatterns,
  transit_supply: rawTransitSupply,
  transit_vehicles: rawTransitVehicles,
  transit_service_dates: rawTransitServiceDates,
  fare_setup: rawFareSetup,
  fare_check: rawFareCheck,
  pareto: rawPareto,
  to_bytes: (raw, mappable) => raw.to_bytes(mappable),
  transit_scenario_summary: rawTransitScenarioSummary,
};

/** Version of this package. */
export const version = "0.1.10";

/** Missing value in the Int32Array columns of the results. */
export const NA_INT32 = -2147483648;

const INT_MAX = 2147483647;
// checkmate's default tolerance for "integerish"
const TOL = Math.sqrt(Number.EPSILON);

// ---------------------------------------------------------------------------
// Loading the WebAssembly module

let ready = false;
let loading = null;
// the compiled module, which the workers of a pool instantiate
let wasmModule = null;

/**
 * Load and compile the WebAssembly module. `buildNetwork()` calls it, so it
 * is only needed to load the module from somewhere else (a URL, a Response,
 * bytes or a WebAssembly.Module) or before `coreVersion()`.
 */
export function init(input) {
  if (ready) return Promise.resolve();
  if (!loading) {
    loading = load(input).then(
      () => {
        ready = true;
      },
      (e) => {
        loading = null;
        throw e;
      },
    );
  }
  return loading;
}

const isNode = typeof process !== "undefined" && process.versions != null && process.versions.node != null;

/** Compile the module from whatever `init()` was given. */
async function compile(input) {
  if (input === undefined) {
    const url = new URL("../pkg/peabiru_bg.wasm", import.meta.url);
    if (url.protocol === "file:") {
      // Node (and Deno, Bun): fetch() does not read file: URLs
      const fs = await import(/* webpackIgnore: true */ /* @vite-ignore */ "node:fs/promises");
      input = await fs.readFile(url);
    } else {
      input = url;
    }
  }
  input = await input;
  if (input instanceof WebAssembly.Module) return input;
  if (typeof input === "string" || input instanceof URL || (typeof Request === "function" && input instanceof Request)) {
    input = await fetch(input);
  }
  if (typeof Response === "function" && input instanceof Response) {
    if (!input.ok) throw new Error(`failed to fetch Wasm: ${input.status} ${input.statusText} fetching '${input.url}'`);
    if (typeof WebAssembly.compileStreaming === "function") {
      try {
        return await WebAssembly.compileStreaming(input.clone());
      } catch {
        // served without the application/wasm type: compile the bytes
      }
    }
    input = await input.arrayBuffer();
  }
  return WebAssembly.compile(input);
}

async function load(input) {
  const module = await compile(input);
  await wasmInit({ module_or_path: module });
  wasmModule = module;
}

/**
 * Load the WebAssembly module synchronously from its bytes or a compiled
 * WebAssembly.Module.
 */
export function initSync(module) {
  if (ready) return;
  if (!(module instanceof WebAssembly.Module)) module = new WebAssembly.Module(module);
  initSyncRaw({ module });
  wasmModule = module;
  ready = true;
}

function needInit() {
  if (!ready) {
    throw new Error("the WebAssembly module is not loaded: await init() or buildNetwork() first");
  }
}

/** Version of the Rust routing core (after `init()` or `buildNetwork()`). */
export function coreVersion() {
  needInit();
  return rawCoreVersion();
}

// ---------------------------------------------------------------------------
// Errors and checks

/**
 * An option that peabiru does not support. peabiru never
 * ignores an argument it cannot honour: requesting it throws this error.
 */
export class UnsupportedError extends Error {
  constructor(message) {
    super(message);
    this.name = "UnsupportedError";
  }
}

function unsupported(what, instead = "") {
  throw new UnsupportedError(`${what} is not supported by peabiru${instead}.`);
}

function fail(name, msg, Kind = RangeError) {
  throw new Kind(`Assertion on '${name}' failed: ${msg}.`);
}

// ---------------------------------------------------------------------------
// A port of the R package's port of checkmate (r/R/checkmate.R), so that the
// same values are accepted and rejected, with the same messages in
// JavaScript's terms: values are read as R vectors (null and undefined are NULL; a
// boolean, number, string or Date is a vector of one; an array or typed
// array is a vector of its elements, with NaN, null and invalid Dates
// missing; an empty array is R's numeric(0); a mix of kinds is a list). An
// argument that is one value refuses it inside an array, also alone: [false]
// is true for JavaScript. Types are named 'boolean', 'number', 'string',
// 'Date', 'null' and
// 'Array' (see bench/compare/argument_errors.json, whose "js" rules turn
// R's messages into these). Positions count from 1, as in R.

const isNA = (v) => v === null || v === undefined || (typeof v === "number" && Number.isNaN(v)) ||
  (v instanceof Date && Number.isNaN(v.getTime()));

function kindOf(v) {
  if (isNA(v)) return null;
  if (typeof v === "boolean") return "logical";
  if (typeof v === "number") return "double";
  if (typeof v === "string") return "character";
  if (v instanceof Date) return "POSIXct";
  return "other";
}

const JS_NAMES = { NULL: "null", logical: "boolean", double: "number", character: "string", list: "Array", POSIXct: "Date" };

/** R's character(0), as toupper() makes of NULL or an empty vector. */
const CHR0 = Object.freeze({ chr0: true });

class Vec {
  constructor(x) {
    this.x = x;
    this.cls = null;
    // the type of an array or typed array, whatever its length
    this.container = null;
    if (x === null || x === undefined) {
      this.type = "NULL";
      this.values = [];
      return;
    }
    if (x === CHR0) {
      this.type = "character";
      this.values = [];
      return;
    }
    let values;
    if (["boolean", "number", "string"].includes(typeof x) || x instanceof Date) values = [x];
    else if (Array.isArray(x) || ArrayBuffer.isView(x)) {
      values = Array.from(x);
      this.container = x.constructor?.name ?? "Array";
    } else {
      this.type = "other";
      this.values = [x];
      this.cls = typeof x === "object" ? "object" : typeof x;
      return;
    }
    this.values = values;
    const kinds = new Set(values.map(kindOf).filter((k) => k !== null));
    if (kinds.size === 0) this.type = "missing";
    else if (kinds.size === 1 && !kinds.has("other")) this.type = [...kinds][0];
    else this.type = "list";
  }

  get length() {
    return this.values.length;
  }

  numeric() {
    return this.type === "double" || (this.type === "missing" && this.values.length === 0);
  }

  na() {
    return this.values.map(isNA);
  }

  guess() {
    if (this.cls !== null) return this.cls;
    if (this.type === "missing") {
      return this.values.length === 0 || this.values.some((v) => typeof v === "number") ? "number" : "boolean";
    }
    return JS_NAMES[this.type] ?? this.type;
  }
}

/** A number as R prints it: 15 significant digits, scientific when shorter. */
function rNum(x) {
  if (Number.isNaN(x)) return "NaN";
  if (x === Infinity) return "Inf";
  if (x === -Infinity) return "-Inf";
  if (x === 0) return "0";
  const [m0, e0] = x.toExponential(14).split("e");
  const m = m0.replace(/0+$/, "").replace(/\.$/, "");
  const exp = Number(e0);
  const sci = `${m}e${exp < 0 ? "-" : "+"}${String(Math.abs(exp)).padStart(2, "0")}`;
  const digits = m.replace("-", "").replace(".", "").length;
  let fixed = x.toFixed(Math.min(100, Math.max(0, digits - 1 - exp)));
  if (fixed.includes(".")) fixed = fixed.replace(/0+$/, "").replace(/\.$/, "");
  return fixed.length > sci.length ? sci : fixed;
}

const cm = {
  typeMsg: (v, expected, nullOk = false) =>
    `Must be of type '${expected}'${nullOk ? " (or 'null')" : ""}, not '${v.guess()}'`,
  integerish(v) {
    if (v.type === "missing") return ["ok", 0];
    if (v.type !== "double") return ["type", 0];
    for (let i = 0; i < v.values.length; i++) {
      const x = v.values[i];
      if (isNA(x)) continue;
      if (x <= -2147483648 || x > 2147483647) return ["range", i + 1];
      if (Math.abs(x - Math.round(x)) > TOL) return ["tol", i + 1];
    }
    return ["ok", 0];
  },
  checkLen(v, len, minLen, maxLen) {
    const n = v.length;
    if (len !== undefined && n !== len) return `Must have length ${rNum(len)}, but has length ${n}`;
    if (minLen !== undefined && n < minLen) return `Must have length >= ${rNum(minLen)}, but has length ${n}`;
    if (maxLen !== undefined && n > maxLen) return `Must have length <= ${rNum(maxLen)}, but has length ${n}`;
    return true;
  },
  /** That a value is one value, and not an array that holds it. */
  single: (v) => v.container === null || `Must be a single value, not a value inside a '${v.container}'`,
  checkMissings(v, anyMissing = true, allMissing = true) {
    const na = v.na();
    if (!anyMissing && na.some(Boolean)) return `Contains missing values (element ${na.indexOf(true) + 1})`;
    if (!allMissing && v.type !== "list" && na.every(Boolean)) return "Contains only missing values";
    return true;
  },
  checkBounds(v, lower = -Infinity, upper = Infinity) {
    if (!v.numeric()) return true;
    const xs = v.values.map((x, i) => [i + 1, x]).filter(([, x]) => !isNA(x));
    if (Number.isFinite(lower) || lower === Infinity) {
      for (const [i, x] of xs) if (x < lower) return `Element ${i} is not >= ${rNum(lower)}`;
    }
    if (Number.isFinite(upper) || upper === -Infinity) {
      for (const [i, x] of xs) if (x > upper) return `Element ${i} is not <= ${rNum(upper)}`;
    }
    return true;
  },
  checkUnique(v, unique = false) {
    if (!unique) return true;
    const seen = [];
    for (let i = 0; i < v.values.length; i++) {
      const x = v.values[i];
      const k = isNA(x) ? "NA" : x instanceof Date ? x.getTime() : x;
      if (seen.includes(k)) return `Contains duplicated values, position ${i + 1}`;
      seen.push(k);
    }
    return true;
  },
  vectorChecks(v, { len, minLen, maxLen, anyMissing = true, allMissing = true, lower, upper, finite = false, unique = false } = {}) {
    for (const r of [cm.checkLen(v, len, minLen, maxLen), cm.checkMissings(v, anyMissing, allMissing), cm.checkBounds(v, lower, upper)]) {
      if (r !== true) return r;
    }
    if (finite && v.numeric() && v.values.some((x) => !isNA(x) && !Number.isFinite(x))) return "Must be finite";
    if ((len === 1 || maxLen === 1) && v.length === 1 && cm.single(v) !== true) return cm.single(v);
    return cm.checkUnique(v, unique);
  },
  checkNumeric(x, o = {}) {
    const v = new Vec(x);
    if (v.type === "NULL") return o.nullOk ? true : "Must be of type 'number', not 'null'";
    if (!(v.numeric() || v.type === "missing")) return cm.typeMsg(v, "number", o.nullOk);
    return cm.vectorChecks(v, o);
  },
  checkIntegerish(x, o = {}) {
    const v = new Vec(x);
    if (v.type === "NULL") return o.nullOk ? true : "Must be of type 'integerish', not 'null'";
    const [err, pos] = cm.integerish(v);
    if (err === "type") return cm.typeMsg(v, "integerish", o.nullOk);
    if (err === "range") return `Must be of type 'integerish', but element ${pos} is not in integer range`;
    if (err === "tol") return `Must be of type 'integerish', but element ${pos} is not close to an integer`;
    // the bounds and the repeats are those of the whole numbers meant
    v.values = v.values.map((e) => (isNA(e) ? e : Math.round(e)));
    return cm.vectorChecks(v, { ...o, finite: false });
  },
  checkCharacter(x, o = {}) {
    const v = new Vec(x);
    if (v.type === "NULL") return o.nullOk ? true : "Must be of type 'string', not 'null'";
    if (!(v.type === "character" || v.type === "missing")) return cm.typeMsg(v, "string", o.nullOk);
    return cm.vectorChecks(v, { ...o, lower: undefined, upper: undefined, finite: false });
  },
  checkLogical(x, o = {}) {
    const v = new Vec(x);
    if (v.type === "NULL") return o.nullOk ? true : "Must be of type 'boolean', not 'null'";
    if (!(v.type === "logical" || v.type === "missing")) return cm.typeMsg(v, "boolean", o.nullOk);
    return cm.vectorChecks(v, { len: o.len, minLen: o.minLen, maxLen: o.maxLen, anyMissing: o.anyMissing, allMissing: o.allMissing });
  },
  /** The checks of a scalar: NA first, then the type, then the length. */
  scalarHead(v, expected, okType, nullOk) {
    if (v.length === 1 && v.type === "missing") return "May not be NA";
    if (v.type === "NULL") return nullOk ? null : `Must be of type '${expected}', not 'null'`;
    if (!okType) return cm.typeMsg(v, expected, nullOk);
    if (v.length !== 1) return "Must have length 1";
    return cm.single(v);
  },
  checkCount(x, positive = false) {
    const v = new Vec(x);
    const h = cm.scalarHead(v, "count", cm.integerish(v)[0] === "ok", false);
    if (h !== true) return h;
    if (Math.round(v.values[0]) < (positive ? 1 : 0)) return `Must be >= ${positive ? 1 : 0}`;
    return true;
  },
  checkInt(x, nullOk = false) {
    const v = new Vec(x);
    const h = cm.scalarHead(v, "single integerish value", cm.integerish(v)[0] === "ok", nullOk);
    return h === null ? true : h;
  },
  checkNumber(x, { lower = -Infinity, upper = Infinity, finite = false, nullOk = false } = {}) {
    const v = new Vec(x);
    const h = cm.scalarHead(v, "number", v.numeric(), nullOk);
    if (h !== true) return h === null ? true : h;
    if (finite && !Number.isFinite(v.values[0])) return "Must be finite";
    return cm.checkBounds(v, lower, upper);
  },
  checkString(x, nullOk = false) {
    const v = new Vec(x);
    const h = cm.scalarHead(v, "string", v.type === "character", nullOk);
    return h === null ? true : h;
  },
  text(v) {
    if (isNA(v)) return typeof v === "number" ? "NaN" : "NA";
    if (typeof v === "number") return rNum(v);
    return String(v);
  },
  setCollapse(values) {
    if (!values.length) return "{}";
    return `{'${[...new Set(values.map(cm.text))].join("','")}'}`;
  },
  checkNames(x, { subsetOf, mustInclude, what = "names" } = {}) {
    const v = new Vec(x);
    if (!["character", "NULL"].includes(v.type) && !(v.type === "missing" && v.length === 0)) return "Must be a character vector";
    if (v.type === "NULL") return `Must have ${what}`;
    const na = v.na();
    if (na.some(Boolean)) return `Must have ${what}, but is NA at position ${na.indexOf(true) + 1}`;
    for (let i = 0; i < v.length; i++) if (v.values[i].length < 1) return `Must have ${what}, but element ${i + 1} is empty`;
    const cap = (s) => s[0].toUpperCase() + s.slice(1);
    if (subsetOf !== undefined) {
      const extra = v.values.filter((s) => !subsetOf.includes(s));
      if (extra.length) return `${cap(what)} must be a subset of ${cm.setCollapse(subsetOf)}, but has additional elements ${cm.setCollapse(extra)}`;
    }
    if (mustInclude !== undefined) {
      const missing = mustInclude.filter((m) => !v.values.includes(m));
      if (missing.length) return `${cap(what)} must include the elements ${cm.setCollapse(mustInclude)}, but is missing elements ${cm.setCollapse(missing)}`;
    }
    return true;
  },
  /**
   * R's toupper(unique(x)) on a mode: strings upper-cased, repeats dropped
   * first; null and [] are character(0); anything else as given (R turns
   * numbers and booleans into text, JavaScript reports their type).
   */
  upperUnique(x) {
    if (x === null || x === undefined) return CHR0;
    const v = new Vec(x);
    if (v.type === "missing" && v.length === 0) return CHR0;
    if (v.type !== "character") return x;
    return [...new Set(v.values)].map((s) => s.toUpperCase());
  },
  /**
   * toupper() of an argument that is one string; anything else as
   * upperUnique() gives it, for the checks to say what it is.
   */
  upperOne(x) {
    if (typeof x === "string") return x.toUpperCase();
    return new Vec(x).length === 1 ? x : cm.upperUnique(x);
  },
  /** checkmate's error: a TypeError about the type, else a RangeError. */
  assert(res, name) {
    if (res === true) return;
    const m = String(res);
    const Kind = m.startsWith("Must be of type") || m.startsWith("Must be a single value") || m.startsWith("Must be a character vector") ? TypeError : RangeError;
    throw new Kind(`Assertion on '${name}' failed: ${m}.`);
  },
  /** checkmate::assert(..., combine = "and"): the first failing check. */
  assertAnd(name, ...checks) {
    for (const c of checks) cm.assert(typeof c === "function" ? c() : c, name);
  },
};

function fmt(x) {
  if (x === Infinity) return "Inf";
  if (x === -Infinity) return "-Inf";
  return String(x);
}

/**
 * The whole number that a number stands for when it is as close to one as
 * cm.integerish() takes; anything else as it is. 29 written as 0.29 * 100 is
 * 28.999999999999996, and means 29.
 */
function whole(x) {
  const v = new Vec(x);
  return v.container === null && v.type === "double" && cm.integerish(v)[0] === "ok" ? Math.round(v.values[0]) : x;
}

const isNumber = (x) => typeof x === "number";
const isIntegerish = (x) => Number.isFinite(x) && Math.abs(x - Math.round(x)) < TOL;

function assertNumber(x, name, { lower = -Infinity, upper = Infinity, finite = false, nullOk = false } = {}) {
  cm.assert(cm.checkNumber(x, { lower, upper, finite, nullOk }), name);
}

/** Checks a count, and gives its whole number, which the callers go on with. */
function assertCount(x, name, positive = false) {
  cm.assert(cm.checkCount(x, positive), name);
  return whole(x);
}

/** Checks a whole number (or null), and gives it. */
function assertInt(x, name, nullOk = false) {
  cm.assert(cm.checkInt(x, nullOk), name);
  return whole(x);
}

function numberList(x, name, kind) {
  const v = new Vec(x);
  if (!(v.numeric() || v.type === "missing")) cm.assert(cm.typeMsg(v, kind), name);
  return v.values.map((e) => (isNA(e) ? NaN : e));
}

function assertIntegerish(x, name, { lower = -Infinity, upper = Infinity, minLen, maxLen, unique = false, nullOk = false } = {}) {
  cm.assert(cm.checkIntegerish(x, {
    lower, upper, anyMissing: false, minLen, maxLen: maxLen === Infinity ? undefined : maxLen, unique, nullOk,
  }), name);
  if (x === null || x === undefined) return null;
  return new Vec(x).values.map((v) => Math.round(v));
}

function assertFlag(x, name) {
  cm.assert(cm.checkLogical(x, { len: 1, anyMissing: false }), name);
}

function assertString(x, name) {
  cm.assert(cm.checkString(x), name);
}

function asStrings(x, name) {
  cm.assert(cm.checkCharacter(x, { minLen: 1, anyMissing: false }), name);
  return new Vec(x).values.map(String);
}

const uniq = (values) => [...new Set(values)];

function warner(options) {
  const f = options && options.onWarning;
  if (f === undefined || f === null) return (m) => console.warn(m);
  if (typeof f !== "function") fail("onWarning", "Must be a function", TypeError);
  return f;
}

function optionsObject(options, name = "options") {
  if (options === undefined || options === null) return {};
  if (typeof options !== "object" || Array.isArray(options)) fail(name, "Must be an object", TypeError);
  return options;
}

// ---------------------------------------------------------------------------
// Inputs

function bytesOf(x, name) {
  if (x instanceof Uint8Array) return x;
  if (x instanceof ArrayBuffer) return new Uint8Array(x);
  if (ArrayBuffer.isView(x)) return new Uint8Array(x.buffer, x.byteOffset, x.byteLength);
  fail(name, "Must be a Uint8Array, an ArrayBuffer or another ArrayBuffer view", TypeError);
}

function column(points, key) {
  return Array.isArray(points) ? points.map((r) => (r === null || r === undefined ? undefined : r[key])) : points[key];
}

/**
 * That the columns `names` of a table given as columns, those it has, are of
 * one length: a shorter one would leave rows without a value.
 */
function sameLengths(table, names, name) {
  if (Array.isArray(table)) return;
  const [first, ...others] = names.filter((c) => typeof table[c]?.length === "number");
  for (const c of others) {
    const [n, m] = [table[first].length, table[c].length];
    if (m !== n) fail(name, `Columns '${first}' and '${c}' must have the same length, not ${n} and ${m}`);
  }
}

/**
 * The points of a call: columns `id`, `lon`, `lat` (an object of
 * arrays), or an array of `{id, lon, lat}` objects.
 */
function pointsInput(points, name, warn, uniqueIds = true) {
  if (points === null || typeof points !== "object") {
    fail(name, "Must be an object of columns {id, lon, lat} or an array of {id, lon, lat} objects", TypeError);
  }
  const missing = Array.isArray(points) ? [] : ["id", "lat", "lon"].filter((c) => points[c] === undefined);
  if (missing.length) {
    fail(name, `Names must include the elements {'id','lat','lon'}, but is missing elements {${missing.map((c) => `'${c}'`).join(",")}}`);
  }
  const idCol = column(points, "id");
  const n = idCol.length;
  const coords = {};
  for (const c of ["lon", "lat"]) {
    const col = column(points, c);
    if (col === null || typeof col !== "object" || typeof col.length !== "number") fail(`${name}.${c}`, "Must be of type 'numeric'", TypeError);
    if (col.length !== n) fail(name, `Columns 'id' and '${c}' must have the same length`);
    const out = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      const v = col[i];
      if (v === null || v === undefined) out[i] = NaN;
      else if (typeof v === "number") out[i] = v;
      else fail(`${name}.${c}`, "Must be of type 'numeric'", TypeError);
    }
    coords[c] = out;
  }
  const ids = new Array(n);
  let cast = false;
  for (let i = 0; i < n; i++) {
    const v = idCol[i];
    if (v === null || v === undefined) ids[i] = null;
    else if (typeof v === "string") ids[i] = v;
    else {
      ids[i] = String(v);
      cast = true;
    }
  }
  if (cast) warn(`'${name}.id' forcefully cast to character.`);
  const na = [];
  for (let i = 0; i < n; i++) if (Number.isNaN(coords.lon[i]) || Number.isNaN(coords.lat[i])) na.push(ids[i]);
  if (na.length) {
    warn(`${na.length} point(s) in '${name}' have missing lon/lat coordinates and will not be routed. Affected id(s): ${na.map((i) => `"${i}"`).join(", ")}.`);
  }
  const seen = new Set();
  const dups = [];
  for (const id of ids) {
    if (seen.has(id)) dups.push(id);
    else seen.add(id);
  }
  if (uniqueIds && dups.length) {
    const d = uniq(dups).map((i) => `"${i}"`);
    const vals = d.length <= 2 ? d.join(" and ") : `${d.slice(0, -1).join(", ")}, and ${d[d.length - 1]}`;
    throw new RangeError(`\`${name}\` must not contain duplicated ids.\n\u2716 Duplicated id${d.length === 1 ? "" : "s"}: ${vals}.`);
  }
  return { ids, lat: coords.lat, lon: coords.lon, points, length: n };
}

const TRANSIT_MODES = ["TRANSIT", "TRAM", "SUBWAY", "RAIL", "BUS", "FERRY", "CABLE_CAR", "GONDOLA", "FUNICULAR"];
const DIRECT_MODES = ["WALK", "BICYCLE", "CAR", "BICYCLE_RENT", "CAR_PARK"];

/** The modes of a call: one street mode, the transit modes and the egress mode. */
function assignMode(mode, modeEgress) {
  const all = [...TRANSIT_MODES, ...DIRECT_MODES];
  // repeats are dropped and the names upper-cased before the checks
  const m = cm.upperUnique(mode);
  cm.assertAnd("mode", cm.checkCharacter(m, { minLen: 1, anyMissing: false }), () => cm.checkNames(m, { subsetOf: all }));
  const modes = new Vec(m).values;
  const egress = cm.upperOne(modeEgress);
  cm.assert(cm.checkString(egress), "modeEgress");
  cm.assert(cm.checkNames(egress, { subsetOf: ["WALK", "BICYCLE", "CAR"] }), "modeEgress");

  let direct = modes.filter((m) => DIRECT_MODES.includes(m));
  const transit = modes.filter((m) => TRANSIT_MODES.includes(m));
  if (direct.length > 1) throw new RangeError(`Please use only 1 of {${direct.map((m) => `'${m}'`).join(",")}} when routing.`);
  if (direct.includes("CAR_PARK") || direct.includes("BICYCLE_RENT")) {
    throw new RangeError("CAR_PARK and BICYCLE_RENT are not supported.");
  }
  let access = [...direct];
  let transitModes = [""];
  let egressMode = "";
  if (transit.length) {
    transitModes = transit.includes("TRANSIT") ? [...TRANSIT_MODES] : transit;
    if (!direct.length) access = direct = ["WALK"];
    egressMode = egress;
  }
  const ml = {
    directModes: direct.join(";"),
    transitMode: transitModes.join(";"),
    accessMode: access.join(";"),
    egressMode,
    transit: !(transitModes.length === 1 && transitModes[0] === ""),
  };
  return ml;
}

const pad = (n, w = 2) => String(n).padStart(w, "0");

/**
 * A date and clock time: a Date (its local date and clock time, in the
 * time zone of the JavaScript runtime) or a string "YYYY-MM-DD HH:MM:SS"
 * (or with "T", or without seconds), taken as it reads.
 */
function clockParts(x, name) {
  if (x instanceof Date) {
    if (Number.isNaN(x.getTime())) fail(name, "Must be a valid Date or a string 'YYYY-MM-DD HH:MM:SS'", TypeError);
    return { y: x.getFullYear(), mo: x.getMonth() + 1, d: x.getDate(), h: x.getHours(), mi: x.getMinutes(), s: x.getSeconds() };
  }
  if (typeof x === "string") {
    const m = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?$/.exec(x.trim());
    if (m) {
      const [y, mo, d, h, mi, s] = m.slice(1).map((v) => (v === undefined ? 0 : Number(v)));
      const t = new Date(Date.UTC(y, mo - 1, d, h, mi, s));
      if (h < 24 && mi < 60 && s < 60 && t.getUTCFullYear() === y && t.getUTCMonth() === mo - 1 && t.getUTCDate() === d) {
        return { y, mo, d, h, mi, s };
      }
    }
  }
  fail(name, "Must be a valid Date or a string 'YYYY-MM-DD HH:MM:SS'", TypeError);
}

function departureOf(p) {
  return {
    date: `${pad(p.y, 4)}-${pad(p.mo)}-${pad(p.d)}`,
    yyyymmdd: p.y * 10000 + p.mo * 100 + p.d,
    seconds: p.h * 3600 + p.mi * 60 + p.s,
  };
}

/** The date and time of departure, required with public transport. */
function assignDeparture(datetime, modeList, name = "departureDatetime") {
  if (datetime === null || datetime === undefined) {
    if (!modeList.transit) datetime = new Date();
    else {
      throw new RangeError(
        "You must pass a 'departureDatetime' for public transport routing. Results depend on the departure time. Supply an explicit Date value to make results reproducible.",
      );
    }
  }
  if (typeof datetime !== "string" && !(datetime instanceof Date)) {
    cm.assert(dateCheck(datetime), name);
  }
  return departureOf(clockParts(datetime, name));
}

/** check_posixct(len = 1, any.missing = FALSE) on a value that is not a string. */
function dateCheck(x) {
  const v = new Vec(x);
  if (v.type === "NULL") return "Must be of type 'Date', not 'null'";
  if (v.type !== "POSIXct" && !(v.type === "missing" && v.values.some((d) => d instanceof Date))) {
    return cm.typeMsg(v, "Date");
  }
  return cm.vectorChecks(v, { len: 1, anyMissing: false });
}

/**
 * `datetime - minutes`: on the absolute time for a Date (as R does with
 * POSIXct), on the clock time for a string.
 */
function minusMinutes(datetime, minutes, name) {
  if (datetime instanceof Date) {
    clockParts(datetime, name);
    return new Date(datetime.getTime() - minutes * 60000);
  }
  const p = clockParts(datetime, name);
  const t = new Date(Date.UTC(p.y, p.mo - 1, p.d, p.h, p.mi, p.s) - minutes * 60000);
  return `${pad(t.getUTCFullYear(), 4)}-${pad(t.getUTCMonth() + 1)}-${pad(t.getUTCDate())} ${pad(t.getUTCHours())}:${pad(t.getUTCMinutes())}:${pad(t.getUTCSeconds())}`;
}

/** The limit of a street mode in minutes: its own, or the trip's when infinite. */
function maxStreetTime(maxTime, speed, maxTripDuration, mode) {
  const v = `max${mode[0].toUpperCase()}${mode.slice(1)}Time`;
  maxTime = whole(maxTime);
  assertNumber(maxTime, v, { lower: 1 });
  if (Number.isFinite(maxTime)) assertCount(maxTime, v, true);
  assertNumber(speed, `${mode}Speed`, { finite: true, nullOk: true });
  maxTripDuration = assertCount(maxTripDuration, "maxTripDuration", true);
  if (speed !== null && speed !== undefined && speed <= 0) {
    throw new RangeError(`Assertion on '${mode}Speed' failed: Must have value greater than 0.`);
  }
  return Number.isFinite(maxTime) ? maxTime : maxTripDuration;
}

/** The trip limit: a street mode alone is capped by its own limit. */
function streetLimits(o, modeList) {
  const walk = maxStreetTime(o.maxWalkTime, o.walkSpeed, o.maxTripDuration, "walk");
  const bike = maxStreetTime(o.maxBikeTime, o.bikeSpeed, o.maxTripDuration, "bike");
  const car = maxStreetTime(o.maxCarTime, null, o.maxTripDuration, "car");
  let trip = assertCount(o.maxTripDuration, "maxTripDuration", true);
  if (!modeList.transit) {
    if (modeList.directModes === "WALK" && walk < trip) trip = walk;
    if (modeList.directModes === "BICYCLE" && bike < trip) trip = bike;
    if (modeList.directModes === "CAR" && car < trip) trip = car;
  }
  return { walk, bike, car, trip };
}

function assignPercentiles(percentiles) {
  const v = assertIntegerish(percentiles, "percentiles", { lower: 1, upper: 99, minLen: 1, maxLen: 5, unique: true });
  return v.sort((a, b) => a - b);
}

/** nThreads: null or Infinity mean all cores. */
function checkThreads(nThreads) {
  if (nThreads === null || nThreads === undefined) return;
  nThreads = whole(nThreads);
  assertNumber(nThreads, "nThreads", { lower: 1 });
  if (Number.isFinite(nThreads)) assertCount(nThreads, "nThreads", true);
}

function checkSpeed(speed, mode) {
  const name = `${mode}Speed`;
  assertNumber(speed, name, { finite: true });
  if (speed <= 0) throw new RangeError(`Assertion on '${name}' failed: Must have value greater than 0.`);
}

function checkMaxLts(maxLts) {
  maxLts = assertCount(maxLts, "maxLts", true);
  if (maxLts < 1 || maxLts > 4) {
    throw new RangeError(`${maxLts} is not a valid value for the maximum Level of Transit Stress (LTS).\nPlease enter a value between 1 and 4.`);
  }
}


// Scenarios: newCarspeeds and newLts, with their checks. A table is an
// object of columns or an array of row objects (as the points); polygons
// and lines are GeoJSON FeatureCollections in WGS 84 with the attributes as
// properties. The object returned is what the engine reads
// (src/scenario.rs): the columns as text (the engine parses them as Java
// does, R5's rule), the geometries flattened; null when the scenario
// changes nothing.
function quoted(v) {
  return `{${v.map((x) => `'${x}'`).join(",")}}`;
}

function scenarioNames(table, must, name) {
  const missing = Array.isArray(table) ? [] : must.filter((c) => table[c] === undefined);
  if (missing.length) fail(name, `Names must include the elements ${quoted(must)}, but is missing elements ${quoted(missing)}`);
}

// checkmate's assert_numeric / assert_integer / assert_character with
// any.missing = FALSE
function scenarioColumn(values, kind, name, { allMissing = true, lower = -Infinity, upper = Infinity } = {}) {
  const v = Array.from(values ?? []);
  const isNa = (x) => x === null || x === undefined || (typeof x === "number" && Number.isNaN(x));
  const ok = v.every((x) => {
    if (isNa(x)) return true;
    if (kind === "character") return typeof x === "string";
    if (kind === "integer") return typeof x === "number" && Number.isInteger(x);
    return typeof x === "number";
  });
  if (!ok) {
    const t = v.find((x) => !isNa(x) && !(kind === "integer" && typeof x === "number" && Number.isInteger(x)));
    const got = typeof t === "string" ? "character" : typeof t === "boolean" ? "logical" : typeof t === "number" ? "double" : typeof t;
    fail(name, `Must be of type '${kind}', not '${got}'`, TypeError);
  }
  if (!allMissing && v.every(isNa)) fail(name, "Contains only missing values");
  const na = v.findIndex(isNa);
  if (na >= 0) fail(name, `Contains missing values (element ${na + 1})`);
  const low = v.findIndex((x) => x < lower);
  if (low >= 0) fail(name, `Element ${low + 1} is not >= ${lower}`);
  const high = v.findIndex((x) => x > upper);
  if (high >= 0) fail(name, `Element ${high + 1} is not <= ${upper}`);
  return v;
}

// R's as.character() of a number, as far as Java's parsers can tell: an
// integer as written, else 15 significant digits in fixed or scientific
// notation as R chooses (100000 as a double is "1e+05").
function rText(x, integer) {
  if (integer) return String(x);
  if (x === Infinity) return "Inf";
  if (x === -Infinity) return "-Inf";
  const [m, e] = x.toExponential(14).split("e");
  const mantissa = m.replace(/0+$/, "").replace(/\.$/, "");
  const exp = Number(e);
  const sci = `${mantissa}e${exp < 0 ? "-" : "+"}${String(Math.abs(exp)).padStart(2, "0")}`;
  const digits = mantissa.replace(/[-.]/g, "").length;
  const fixed = x.toFixed(Math.min(100, Math.max(0, digits - 1 - exp)));
  return fixed.length <= sci.length ? fixed : sci;
}

function geojsonFeatures(fc, name) {
  if (fc === null || typeof fc !== "object" || fc.type !== "FeatureCollection" || !Array.isArray(fc.features)) {
    fail(name, "Must be a GeoJSON FeatureCollection", TypeError);
  }
  // GeoJSON is WGS 84; a crs member (old GeoJSON) must say so
  const crs = fc.crs?.properties?.name;
  if (crs !== undefined && !/(EPSG::?4326|CRS84)$/.test(crs)) {
    throw new RangeError(`The CRS of parameter \`${name}\` must be WGS 84 (EPSG 4326).`);
  }
  return fc.features;
}

function isFeatureCollection(x) {
  return x !== null && typeof x === "object" && x.type === "FeatureCollection";
}

function featureProperties(features, must, name) {
  const props = features.length ? Object.keys(features[0]?.properties ?? {}) : [];
  const missing = must.filter((k) => !props.includes(k));
  if (missing.length) {
    fail(name, `Names must include the elements ${quoted([...must, "geometry"])}, but is missing elements ${quoted(missing)}`);
  }
  return (k) => features.map((f) => f?.properties?.[k]);
}

function geometryTypes(features, choices, name) {
  const types = [...new Set(features.map((f) => f?.geometry?.type))];
  const upper = (t) => String(t).replace(/([a-z])([A-Z])/g, "$1$2").toUpperCase();
  const want = quoted(choices.map(upper));
  if (!types.length) fail(name, `Must be a subset of ${want}, not empty`);
  const extra = types.filter((x) => !choices.includes(x));
  if (extra.length) fail(name, `Must be a subset of ${want}, but has additional elements ${quoted(extra.map(upper))}`);
}

// The warning when a scenario is used on a network with elevation: R5's
// scenario copy of the network has no slope costs.
function elevationWarning(network, warn) {
  if (network && network.info().elevation !== "NONE") {
    warn("A scenario was used for this calculation. This may affect results for WALK or BICYCLE due to missing elevation.");
  }
}

function scenarioSpec(o, network, warn) {
  // a number >= 0 and finite, then a clear error for NaN
  if (!isNumber(o.carspeedScale)) {
    fail("carspeedScale", `Must be of type 'numeric', not '${o.carspeedScale === null ? "null" : typeof o.carspeedScale}'`, TypeError);
  }
  if (o.carspeedScale < 0) fail("carspeedScale", "Element 1 is not >= 0");
  if (o.carspeedScale === Infinity) fail("carspeedScale", "Must be finite");
  if (Number.isNaN(o.carspeedScale)) {
    throw new RangeError("'carspeedScale' must be a number that is not NaN");
  }
  const spec = { car: "none", carspeed_scale: o.carspeedScale, lts: "none" };
  let changed = false;
  const given = (x) => x !== null && x !== undefined;
  if (given(o.newCarspeeds) || o.carspeedScale !== 1) {
    changed = true;
    elevationWarning(network, warn);
    const t = o.newCarspeeds;
    if (isFeatureCollection(t)) {
      const features = geojsonFeatures(t, "newCarspeeds");
      const prop = featureProperties(features, ["poly_id", "scale", "priority"], "names(new_speeds_poly)");
      scenarioColumn(prop("poly_id"), "character", "new_speeds_poly$poly_id");
      const scale = scenarioColumn(prop("scale"), "numeric", "new_speeds_poly$scale");
      const priority = scenarioColumn(prop("priority"), "integer", "new_speeds_poly$priority");
      geometryTypes(features, ["Polygon", "MultiPolygon"], "unique(as.character(sf::st_geometry_type(new_speeds_poly)))");
      const x = [], y = [], ringLen = [], ringPolygon = [], polygonFeature = [];
      features.forEach((f, k) => {
        const parts = f.geometry.type === "MultiPolygon" ? f.geometry.coordinates : [f.geometry.coordinates];
        for (const poly of parts) {
          for (const ring of poly) {
            // the engine writes them as GDAL does for R5
            for (const c of ring) {
              x.push(c[0]);
              y.push(c[1]);
            }
            ringLen.push(ring.length);
            ringPolygon.push(polygonFeature.length);
          }
          polygonFeature.push(k);
        }
      });
      Object.assign(spec, {
        car: "polygon", poly_x: Float64Array.from(x), poly_y: Float64Array.from(y),
        ring_len: Int32Array.from(ringLen), ring_polygon: Int32Array.from(ringPolygon),
        polygon_feature: Int32Array.from(polygonFeature),
        scale: Float64Array.from(scale), priority: Float64Array.from(priority),
      });
    } else if (given(t)) {
      if (typeof t !== "object") {
        fail("newCarspeeds", "Must be a table (an object of columns or an array of rows) or a GeoJSON FeatureCollection", TypeError);
      }
      scenarioNames(t, ["osm_id", "max_speed", "speed_type"], "names(dt)");
      sameLengths(t, ["osm_id", "max_speed", "speed_type"], "newCarspeeds");
      const ids = scenarioColumn(column(t, "osm_id"), "numeric", "dt$osm_id", { allMissing: false });
      const speeds = scenarioColumn(column(t, "max_speed"), "numeric", "dt$max_speed", { allMissing: false });
      const types = [...new Set(Array.from(column(t, "speed_type") ?? []))];
      if (!(types.length === 1 && ["km/h", "scale"].includes(types[0]))) {
        fail('length(unique(dt$speed_type)) == 1 && dt$speed_type[1] %in% c("km/h", "scale")', "Must be TRUE");
      }
      Object.assign(spec, {
        car: types[0],
        car_ids: ids.map((v) => rText(v, Number.isSafeInteger(v))),
        car_values: speeds.map((v) => rText(v, false)),
      });
    }
  }
  if (given(o.newLts)) {
    changed = true;
    elevationWarning(network, warn);
    const t = o.newLts;
    if (isFeatureCollection(t)) {
      const features = geojsonFeatures(t, "newLts");
      const prop = featureProperties(features, ["line_id", "lts", "priority"], "names(new_lts_lines)");
      scenarioColumn(prop("line_id"), "character", "new_lts_lines$line_id");
      const lts = scenarioColumn(prop("lts"), "integer", "new_lts_lines$lts", { lower: 1, upper: 4 });
      scenarioColumn(prop("priority"), "integer", "new_lts_lines$priority");
      geometryTypes(features, ["LineString"], "unique(as.character(sf::st_geometry_type(new_lts_lines)))");
      const x = [], y = [], len = [];
      for (const f of features) {
        for (const c of f.geometry.coordinates) {
          x.push(c[0]);
          y.push(c[1]);
        }
        len.push(f.geometry.coordinates.length);
      }
      Object.assign(spec, {
        lts: "line", line_x: Float64Array.from(x), line_y: Float64Array.from(y),
        line_len: Int32Array.from(len), line_lts: Int32Array.from(lts),
      });
    } else {
      if (typeof t !== "object") {
        fail("newLts", "Must be a table (an object of columns or an array of rows) or a GeoJSON FeatureCollection", TypeError);
      }
      scenarioNames(t, ["osm_id", "lts"], "names(dt)");
      sameLengths(t, ["osm_id", "lts"], "newLts");
      const ids = scenarioColumn(column(t, "osm_id"), "numeric", "dt$osm_id", { allMissing: false });
      const lts = scenarioColumn(column(t, "lts"), "integer", "dt$lts", { allMissing: false });
      Object.assign(spec, {
        lts: "way",
        lts_ids: ids.map((v) => rText(v, Number.isSafeInteger(v))),
        lts_values: lts.map((v) => String(v)),
      });
    }
  }
  return changed ? spec : null;
}

function checkOutputDir(outputDir) {
  if (outputDir !== null && outputDir !== undefined) {
    assertString(outputDir, "outputDir");
    unsupported("Writing results to 'outputDir'");
  }
}

/** The checks every routing function makes; returns the seed for the core. */
function commonChecks(o) {
  assertCount(o.drawsPerMinute, "drawsPerMinute", true);
  const seed = assertInt(o.seed, "seed", true);
  checkSpeed(o.walkSpeed, "walk");
  checkSpeed(o.bikeSpeed, "bike");
  assertCount(o.maxRides, "maxRides", true);
  checkMaxLts(o.maxLts);
  checkThreads(o.nThreads);
  assertFlag(o.verbose, "verbose");
  assertFlag(o.progress, "progress");
  // Without a seed the draws differ from call to call: a seed drawn at
  // random here.
  if (seed === null || seed === undefined) return (Math.random() * 4294967296) | 0;
  return seed;
}

/**
 * The seed handed to the core: with a fare structure and no `seed`, none
 * (R5's McRAPTOR then samples its departure times from the origin alone);
 * otherwise commonChecks()'s.
 */
function mcSeed(seed, opt, fares) {
  return fares !== null && (opt.seed === null || opt.seed === undefined) ? null : seed;
}

/** Refuses a date without public transport service; warns when few services run. */
async function checkTransitAvailabilityOnDate(network, departure, warn, signal) {
  if (network.info().car_only) throw new Error("the network has no public transport: it was built for cars alone (carOnly)");
  const [total, active] = await network._availability(departure.yyyymmdd, signal);
  const pct = total === 0 ? 0 : active / total;
  if (pct === 0) {
    throw new RangeError(
      `There are no transit services available on the selected departure date: "${departure.date}". Please ensure there is a GTFS in your data & that the departure date falls within the GTFS calendar.`,
    );
  }
  if (pct < 0.2) warn("Less than 20% of the transit services in the GTFS are running on the selected departure date.");
}

function assertNetwork(x) {
  if (!(x instanceof Network)) {
    throw new TypeError("Assertion on 'network' failed: Must be a peabiru Network (see buildNetwork()).");
  }
}

const DEFAULTS = {
  mode: "WALK",
  modeEgress: "WALK",
  departureDatetime: null,
  timeWindow: 10,
  percentiles: 50,
  maxWalkTime: Infinity,
  maxBikeTime: Infinity,
  maxCarTime: Infinity,
  maxTripDuration: 120,
  walkSpeed: 3.6,
  bikeSpeed: 12,
  maxRides: 3,
  maxLts: 2,
  fareStructure: null,
  maxFare: Infinity,
  newCarspeeds: null,
  carspeedScale: 1,
  newLts: null,
  drawsPerMinute: 5,
  seed: null,
  nThreads: null,
  verbose: false,
  progress: true,
  outputDir: null,
};

/** Options with the defaults; unknown names are an error (never ignored). */
function withDefaults(options, extra, known) {
  const o = optionsObject(options);
  const names = new Set([...known, ...Object.keys(extra), "onWarning", "signal"]);
  for (const k of Object.keys(o)) {
    if (!names.has(k)) throw new TypeError(`unknown option '${k}'`);
  }
  const out = { ...extra };
  for (const k of known) out[k] = DEFAULTS[k];
  for (const [k, v] of Object.entries(o)) if (v !== undefined) out[k] = v;
  checkSignal(out.signal);
  return out;
}

/** That `signal`, when given, is an AbortSignal (an AbortController is not). */
function checkSignal(signal) {
  if (signal === undefined || signal === null) return;
  const ok = typeof signal === "object" && typeof signal.aborted === "boolean" &&
    typeof signal.addEventListener === "function" && typeof signal.removeEventListener === "function";
  if (!ok) fail("signal", "Must be an AbortSignal", TypeError);
}

/** checkSignal(), and the error of a signal that is aborted already. */
function checkAborted(signal) {
  checkSignal(signal);
  if (signal && signal.aborted) throw abortError(signal);
}

const COMMON = [
  "mode", "modeEgress", "maxWalkTime", "maxBikeTime", "maxCarTime", "maxTripDuration", "walkSpeed",
  "bikeSpeed", "maxRides", "maxLts", "newCarspeeds", "carspeedScale", "newLts", "drawsPerMinute", "seed",
  "nThreads", "verbose", "progress", "outputDir",
];

// ---------------------------------------------------------------------------
// The pool of workers

const ERRORS = { Error, TypeError, RangeError, UnsupportedError, RuntimeError: WebAssembly.RuntimeError };

/** An error sent by a worker, rebuilt with the class it had there. */
function revive({ name, message }) {
  const Kind = Object.hasOwn(ERRORS, name) ? ERRORS[name] : Error;
  const e = new Kind(message);
  if (e.name !== name) e.name = name;
  return e;
}

/** A missing destination id is an error. */
function destinationIds(d) {
  if (d.ids.some((i) => i === null || i === undefined)) {
    throw new RangeError("'destinations.id' cannot be missing.");
  }
}

const snakeCase = (s) => s.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

/**
 * An error of the engine in the terms of the options: its parameter names,
 * which are in snake_case, in camelCase; its refusals ("not
 * supported: ...") as UnsupportedError.
 */
function engineError(e) {
  if (!(e instanceof Error) || e.name === "AbortError") return e;
  const options = new Set([...Object.keys(DEFAULTS), "fareStructure", "maxFare", "fareCutoffs", "suboptimalMinutes",
    "shortestPath", "allToAll", "dropGeometry", "osmLinkIds", "rideDetails", "edgeIds", "carOnly", "roadFeatures", "surfaceSpeeds", "byTrip", "waitFactor", "capacity", "capacityLimit", "stopTimes", "opportunitiesColnames", "decayFunction", "decayValue",
    "cutoffs", "breakdown", "arrivalDatetime", "zoom", "polygonOutput", "radius", "gpsAccuracy", "baseFare", "nFacilities", "minGain",
    "unreachableTime"].map(snakeCase));
  let message = e.message.replace(/\b[a-z]+(?:_[a-z0-9]+)+\b/g, (w) => {
    return options.has(w) ? w.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase()) : w;
  });
  if (/^not supported: /.test(message) && !(e instanceof UnsupportedError)) return new UnsupportedError(message);
  if (message === e.message) return e;
  const out = new (Object.getPrototypeOf(e).constructor)(message);
  if (out.name !== e.name) out.name = e.name;
  return out;
}

function abortError(signal) {
  if (signal.reason !== undefined) return signal.reason;
  return typeof DOMException === "function" ? new DOMException("This operation was aborted", "AbortError") : Object.assign(new Error("This operation was aborted"), { name: "AbortError" });
}

const WORKER_FILE = "./worker.js";

/** Start a worker running lib/worker.js, with one interface in Node and browsers. */
async function spawnWorker() {
  let w;
  if (isNode) {
    const { Worker: NodeWorker } = await import(/* webpackIgnore: true */ /* @vite-ignore */ "node:worker_threads");
    // a worker inherits the process's flags, and --input-type (for code
    // given with -e or on stdin) would stop it from loading worker.js
    const inputType = (a) => a.startsWith("--input-type");
    const options = process.execArgv.some(inputType) ? { execArgv: process.execArgv.filter((a) => !inputType(a)) } : {};
    // not in the form bundlers look for: this branch only runs unbundled, in Node
    w = new NodeWorker(new URL(WORKER_FILE, import.meta.url), options);
    return {
      post: (msg, transfer) => w.postMessage(msg, transfer),
      listen(onMessage, onError) {
        w.on("message", onMessage);
        w.on("error", onError);
        w.on("exit", (code) => onError(new Error(`a peabiru worker stopped (exit code ${code})`)));
      },
      terminate: () => {
        w.removeAllListeners();
        w.on("error", () => {});
        w.terminate();
      },
      ref: () => w.ref(),
      unref: () => w.unref(),
    };
  }
  if (typeof Worker !== "function") throw new Error("Workers are not available here: build the network with nThreads: 1");
  // this exact form lets bundlers (Vite, webpack 5) find and emit the worker
  w = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
  return {
    post: (msg, transfer) => w.postMessage(msg, transfer),
    listen(onMessage, onError) {
      w.onmessage = (e) => onMessage(e.data);
      w.onerror = (e) => {
        e.preventDefault();
        onError(new Error(`a peabiru worker failed: ${e.message || "could not load lib/worker.js"}`));
      };
      w.onmessageerror = () => onError(new Error("a peabiru worker sent a message that could not be read"));
    },
    terminate: () => {
      w.onmessage = w.onerror = w.onmessageerror = null;
      w.terminate();
    },
    ref() {},
    unref() {},
  };
}

/**
 * Workers that each hold a copy of the network. A call is a list of tasks
 * (one per share of the origins); idle workers take them from one queue.
 * A worker that is stopped (an aborted call, a crash) is replaced by a new
 * one built from the kept input bytes.
 */
class Pool {
  constructor(size, module, input) {
    this.module = module;
    // { pbf, feeds, tif, elevation, streetNames, carHierarchy, carOnly }, what
    // every worker builds its network from, or { saved }, the bytes of a saved network that each reads
    this.input = input;
    this.queue = [];
    // key -> the slot that last ran a task with that key (see pump())
    this.affinity = new Map();
    this.closed = false;
    this.nextId = 0;
    this.slots = Array.from({ length: size }, () => this.start(true));
    this.ready = Promise.all(this.slots.map((s) => s.built));
  }

  get size() {
    return this.slots.length;
  }

  /** A new worker, building its network. */
  start(initial = false) {
    const slot = { state: "building", task: null, initial, worker: null, info: null, warnings: null };
    slot.built = new Promise((resolve, reject) => {
      slot.onBuilt = resolve;
      slot.onFailed = reject;
    });
    // an initial build that fails rejects buildNetwork(); a later one is
    // reported to the calls waiting for workers
    if (!initial) slot.built.catch(() => {});
    spawnWorker().then(
      (worker) => {
        if (this.closed || slot.state === "stopped") {
          worker.terminate();
          return;
        }
        slot.worker = worker;
        worker.listen(
          (msg) => this.message(slot, msg),
          (e) => this.crash(slot, e),
        );
        this.refs();
        const { saved, pbf, feeds, tif, elevation, streetNames, carHierarchy, carOnly, roadFeatures, surfaceSpeeds } = this.input;
        worker.post({ type: "build", module: this.module, saved, pbf, feeds, tif, elevation, streetNames, carHierarchy, carOnly, roadFeatures, surfaceSpeeds }, []);
      },
      (e) => this.failed(slot, e),
    );
    return slot;
  }

  failed(slot, error) {
    if (slot.state === "stopped") return;
    slot.state = "failed";
    slot.error = error;
    if (slot.worker) slot.worker.terminate();
    slot.worker = null;
    slot.onFailed(error);
    this.pump();
  }

  message(slot, msg) {
    if (msg.type === "ready") {
      slot.state = "idle";
      slot.initial = false;
      slot.info = msg.info;
      slot.warnings = msg.warnings;
      slot.hasTif = msg.hasTif;
      slot.onBuilt();
      this.pump();
    } else if (msg.type === "failed") {
      this.failed(slot, revive(msg.error));
    } else if (msg.type === "done") {
      const task = slot.task;
      slot.task = null;
      slot.state = "idle";
      if (msg.fatal) this.replace(slot);
      if (task && task.id === msg.id) {
        if (msg.error) task.reject(revive(msg.error));
        else task.resolve(msg.result);
      }
      this.pump();
    }
  }

  /** The worker died (an uncaught error, or it exited). */
  crash(slot, error) {
    if (slot.state === "stopped" || slot.state === "failed") return;
    if (slot.state === "building") {
      this.failed(slot, error);
      return;
    }
    const task = slot.task;
    this.replace(slot);
    if (task) task.reject(error);
    this.pump();
  }

  /** Stop a worker and put a new one, building, in its place. */
  replace(slot) {
    const k = this.slots.indexOf(slot);
    slot.state = "stopped";
    if (slot.worker) slot.worker.terminate();
    slot.worker = null;
    slot.task = null;
    if (k >= 0 && !this.closed) this.slots[k] = this.start();
  }

  /**
   * Hand queued tasks to idle workers, in order. A task with a `key` goes
   * to the worker that last ran a task with the same key when that one is
   * idle: it may have kept what the task needs (a surface's grid linkage).
   */
  pump() {
    while (this.queue.length) {
      const task = this.queue[0];
      const last = task.key === undefined ? undefined : this.affinity.get(task.key);
      const slot = last && last.state === "idle" ? last : this.slots.find((s) => s.state === "idle");
      if (!slot) break;
      this.queue.shift();
      if (task.key !== undefined) this.affinity.set(task.key, slot);
      slot.state = "busy";
      slot.task = task;
      task.slot = slot;
      slot.worker.post({ type: "call", id: task.id, fn: task.fn, args: task.args }, task.transfer);
      // the arguments now belong to the worker
      task.args = task.transfer = null;
    }
    if (this.queue.length && this.slots.every((s) => s.state === "failed")) {
      const error = this.slots[0].error;
      for (const task of this.queue.splice(0)) task.reject(error);
    }
    this.refs();
  }

  /**
   * In Node, a worker keeps the process alive only while it works for a
   * call (or builds a network a call waits for): a program can end without
   * freeing its networks.
   */
  refs() {
    const waiting = this.queue.length > 0;
    for (const s of this.slots) {
      if (!s.worker) continue;
      if (s.state === "busy" || (s.state === "building" && (waiting || s.initial))) s.worker.ref();
      else s.worker.unref();
    }
  }

  /**
   * Run `fn` once per entry of `calls` (`{args, transfer}`), each on a
   * worker; resolves to the results in the order of `calls`. Tasks with a
   * `key` prefer the worker that last ran that key (see pump()).
   */
  run(fn, calls, signal, key) {
    if (this.closed) return Promise.reject(new Error("this Network was freed"));
    return new Promise((resolve, reject) => {
      const tasks = [];
      const results = new Array(calls.length);
      let left = calls.length;
      let settled = false;
      const finish = (error) => {
        if (settled) return;
        settled = true;
        if (signal) signal.removeEventListener("abort", onAbort);
        if (error === undefined) {
          resolve(results);
          return;
        }
        // the call failed: drop its tasks that did not start; those that
        // run finish and are ignored (or are stopped, on abort)
        this.queue = this.queue.filter((t) => !tasks.includes(t));
        reject(error);
      };
      const onAbort = () => {
        if (settled) return;
        for (const t of tasks) if (t.slot && t.slot.task === t) this.replace(t.slot);
        finish(abortError(signal));
        this.pump();
      };
      // before the tasks are queued: a signal that refuses it rejects the call
      if (signal) signal.addEventListener("abort", onAbort, { once: true });
      calls.forEach((c, k) => {
        const task = {
          id: this.nextId++,
          fn,
          key,
          args: c.args,
          transfer: c.transfer || [],
          slot: null,
          resolve: (r) => {
            results[k] = r;
            if (--left === 0) finish();
          },
          reject: (e) => finish(e),
        };
        tasks.push(task);
        this.queue.push(task);
      });
      this.pump();
    });
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    const error = new Error("this Network was freed");
    for (const s of this.slots) {
      const task = s.task;
      s.state = "stopped";
      if (s.worker) s.worker.terminate();
      s.worker = null;
      s.task = null;
      if (task) task.reject(error);
    }
    for (const task of this.queue.splice(0)) task.reject(error);
    this.input = null;
  }
}

/** Number of cores: `navigator.hardwareConcurrency`, or Node's `os.availableParallelism()`. */
async function cores() {
  const n = globalThis.navigator && globalThis.navigator.hardwareConcurrency;
  if (Number.isInteger(n) && n > 0) return n;
  if (isNode) {
    const os = await import(/* webpackIgnore: true */ /* @vite-ignore */ "node:os");
    return typeof os.availableParallelism === "function" ? os.availableParallelism() : os.cpus().length || 1;
  }
  return 1;
}

/**
 * The input bytes as the workers receive them: in one SharedArrayBuffer
 * where there is one (Node, and pages that are cross-origin isolated), so
 * that every worker reads the same memory; otherwise in a copy of our own,
 * which each worker receives as a structured clone that it drops once its
 * network is built. Either way the pool keeps this one copy, to build a
 * new worker after an aborted call.
 */
function shareBytes(bytes) {
  const canShare = typeof SharedArrayBuffer === "function" && globalThis.crossOriginIsolated !== false;
  if (canShare) {
    const out = new Uint8Array(new SharedArrayBuffer(bytes.byteLength));
    out.set(bytes);
    return out;
  }
  return bytes.slice();
}

// ---------------------------------------------------------------------------
// The network

const PRIVATE = Symbol("peabiru.Network");

/**
 * A transport network built by `buildNetwork()`: the street network and,
 * when GTFS feeds were given, the public transport layer, in the memory of
 * the WebAssembly module, or in the memory of each of its workers. Call
 * `free()` when done with it.
 */
export class Network {
  #raw = null;
  #pool = null;
  #info;
  #warnings;
  #freed = false;

  /** @internal use buildNetwork() or loadNetwork() */
  constructor(token, raw, pool, hasTif = false) {
    if (token !== PRIVATE) throw new TypeError("use buildNetwork() to build a Network, or loadNetwork() to read a saved one");
    this._hasTif = hasTif;
    if (raw) {
      this.#raw = raw;
      const [stops, patterns, services, frequencies] = raw.transit_sizes();
      this.#info = { vertices: raw.n_vertices(), edges: raw.n_edges(), elevation: raw.elevation(), street_names: raw.has_street_names(), car_hierarchy: raw.has_car_hierarchy(), car_only: raw.is_car_only(), road_features: raw.has_road_features(), feeds: Array.from(raw.feed_ids()), stops, patterns, services, frequencies: frequencies === 1 };
      this.#warnings = Array.from(raw.build_warnings());
    } else {
      this.#pool = pool;
      this.#info = pool.slots[0].info;
      this.#warnings = pool.slots[0].warnings;
    }
  }

  #alive() {
    if (this.#freed) throw new Error("this Network was freed");
  }

  /** Release the network's memory and stop its workers; the network cannot be used afterwards. */
  free() {
    if (this.#freed) return;
    this.#freed = true;
    if (this.#raw) this.#raw.free();
    if (this.#pool) this.#pool.close();
    this.#raw = this.#pool = null;
  }

  /** Workers of the network: 0 when it routes on the calling thread. */
  get workers() {
    this.#alive();
    return this.#pool ? this.#pool.size : 0;
  }

  /** Sizes of the network. */
  info() {
    this.#alive();
    return { ...this.#info, feeds: [...this.#info.feeds] };
  }

  /**
   * Services in the network and services running on a date (a Date, or a
   * string "YYYY-MM-DD"), as they are counted before routing.
   */
  async transitAvailability(date) {
    let p;
    if (typeof date === "string" && /^\d{4}-\d{2}-\d{2}$/.test(date.trim())) p = clockParts(`${date.trim()} 00:00:00`, "date");
    else p = clockParts(date, "date");
    const [services, active] = await this._availability(departureOf(p).yyyymmdd);
    return { services, active };
  }

  /**
   * Warnings about the build, which buildNetwork() also hands to
   * `onWarning`: those about the elevation raster (samples stored
   * wrapped around, beyond +/-3276.7 m, such as SRTM's -32768 voids, or
   * equal to the raster's no-data value; street points near a pixel
   * boundary of a projected raster). GTFS feeds with errors of priority HIGH
   * are an error instead.
   */
  buildWarnings() {
    this.#alive();
    return [...this.#warnings];
  }

  /**
   * The network as bytes, to keep (in a file, in IndexedDB, on a server)
   * and give to `loadNetwork()` later instead of building it again. With
   * `mappable`, in the format that `loadNetwork()` uses without a second
   * copy in memory.
   */
  async toBytes(options) {
    this.#alive();
    const o = optionsObject(options);
    for (const k of Object.keys(o)) {
      if (!["mappable", "signal"].includes(k)) throw new TypeError(`unknown option '${k}'`);
    }
    const mappable = o.mappable === undefined ? false : o.mappable;
    assertFlag(mappable, "mappable");
    return await this._one("to_bytes", [mappable], o.signal);
  }

  /**
   * @internal The network of a scenario (the encoded modifications of
   * applyTransitScenario()): a new Network that routes as this one does,
   * on the calling thread or on as many workers of its own.
   */
  async _scenario(modifications, signal) {
    this.#alive();
    checkAborted(signal);
    try {
      if (this.#raw) return new Network(PRIVATE, rawApplyTransitScenario(this.#raw, modifications), null, this._hasTif);
      // one worker applies the scenario and hands the new network as the
      // bytes of a saved one, which the workers of the new network read
      const [bytes] = await this.#pool.run("transit_scenario", [{ args: [modifications] }], signal);
      const pool = new Pool(this.#pool.size, wasmModule, { saved: shareBytes(bytes) });
      try {
        await pool.ready;
      } catch (e) {
        pool.close();
        throw e;
      }
      return new Network(PRIVATE, null, pool, this._hasTif);
    } catch (e) {
      throw engineError(e);
    }
  }

  /** @internal `[services, active]` on a yyyymmdd date. */
  async _availability(yyyymmdd, signal) {
    this.#alive();
    checkAborted(signal);
    if (this.#raw) return this.#raw.transit_availability(yyyymmdd);
    const [r] = await this.#pool.run("availability", [{ args: [yyyymmdd] }], signal);
    return r;
  }

  /** @internal `RAW[fn](network, ...args)` on one instance: inline, or on one worker. */
  async _one(fn, args, signal) {
    try {
      return await this.#one(fn, args, signal);
    } catch (e) {
      throw engineError(e);
    }
  }

  async #one(fn, args, signal) {
    this.#alive();
    checkAborted(signal);
    if (this.#raw) return RAW[fn](this.#raw, ...args);
    const [r] = await this.#pool.run(fn, [{ args }], signal);
    return r;
  }

  /**
   * @internal assign_demand(network, ...args): inline, on one worker, or
   * on up to `nThreads` workers when there are `units` origins (method
   * shortest) or destinations (frequency_share) with demand to share out.
   * Each worker works out the loads of a contiguous share of them
   * (assign_demand_part) and one adds the shares up in their order
   * (assign_demand_merge): the sums are added in the order of a call in
   * one piece, so the tables are the same whatever the number of workers.
   */
  async _assign(args, units, nThreads, signal) {
    try {
      return await this.#assign(args, units, nThreads, signal);
    } catch (e) {
      throw engineError(e);
    }
  }

  async #assign(args, units, nThreads, signal) {
    this.#alive();
    checkAborted(signal);
    if (this.#raw) return RAW.assign_demand(this.#raw, ...args);
    const pool = this.#pool;
    const wanted = nThreads === null || nThreads === undefined || !Number.isFinite(nThreads) ? pool.size : Math.round(nThreads);
    const k = Math.max(1, Math.min(pool.size, wanted, units));
    if (k === 1) {
      const [r] = await pool.run("assign_demand", [{ args }], signal);
      return r;
    }
    const calls = [];
    for (let c = 0; c < k; c++) calls.push({ args: [...args, c, k] });
    const parts = await pool.run("assign_demand_part", calls, signal);
    checkAborted(signal);
    const [r] = await pool.run("assign_demand_merge", [{ args: [...args, parts], transfer: parts.map((b) => b.buffer) }], signal);
    return r;
  }

  /** @internal The street edges (the columns of the core's street_edges), from one instance. */
  async _edges(signal) {
    this.#alive();
    checkAborted(signal);
    if (this.#raw) return RAW.street_edges(this.#raw);
    const [r] = await this.#pool.run("street_edges", [{ args: [] }], signal);
    return r;
  }

  /**
   * @internal Run a routing function on the origins: inline, or on up to
   * `nThreads` workers, each with a contiguous share of the origins.
   * `args(olat, olon)` gives the arguments after the network. Resolves to
   * `[{offset, result}]` in origin order. Shares with the same `key` go to
   * the same workers when they are idle (see Pool.pump()).
   */
  async _route(fn, o, args, nThreads, signal, key) {
    try {
      return await this.#route(fn, o, args, nThreads, signal, key);
    } catch (e) {
      throw engineError(e);
    }
  }

  async #route(fn, o, args, nThreads, signal, key) {
    this.#alive();
    checkAborted(signal);
    if (this.#raw) return [{ offset: 0, result: RAW[fn](this.#raw, ...args(o.lat, o.lon)) }];
    const pool = this.#pool;
    const wanted = nThreads === null || nThreads === undefined || !Number.isFinite(nThreads) ? pool.size : Math.round(nThreads);
    // one contiguous block per worker: smaller blocks were slower (every
    // block links the destinations and sets a call up again)
    const k = Math.max(1, Math.min(pool.size, wanted, o.length));
    const calls = [];
    const offsets = [];
    for (let c = 0, start = 0; c < k; c++) {
      const len = Math.floor(o.length / k) + (c < o.length % k ? 1 : 0);
      const lat = o.lat.slice(start, start + len);
      const lon = o.lon.slice(start, start + len);
      calls.push({ args: args(lat, lon), transfer: [lat.buffer, lon.buffer] });
      offsets.push(start);
      start += len;
    }
    const results = await pool.run(fn, calls, signal, key);
    return results.map((result, c) => ({ offset: offsets[c], result }));
  }
}

/** The input's `nThreads`: 1 by default; 0, null or Infinity for all cores. */
async function buildThreads(o) {
  if (!("nThreads" in o) || o.nThreads === undefined) return 1;
  const n = o.nThreads;
  if (n === null || n === 0 || n === Infinity) return cores();
  return assertCount(n, "nThreads", true);
}

const SURFACE_FACTORS = ["paved", "roughPaved", "cobble", "compacted", "gravel", "earth", "soft"];
const SMOOTHNESS_SPEEDS = ["intermediate", "bad", "veryBad", "horrible", "veryHorrible", "impassable"];

/** The network, once its warnings are handed on; an `onWarning` that throws frees it. */
function warned(network, warn) {
  try {
    for (const w of network.buildWarnings()) warn(w);
  } catch (e) {
    network.free();
    throw e;
  }
  return network;
}

/**
 * `surfaceSpeeds` as the engine takes it: the names and the numbers of the
 * values to replace in its table (none for true), and no names for false.
 */
function surfaceSpeedsArg(x) {
  if (typeof x === "boolean") return [x ? [] : undefined, new Float64Array(0)];
  const isTable = x !== null && typeof x === "object" && !Array.isArray(x) && !ArrayBuffer.isView(x);
  if (!isTable || Object.keys(x).length === 0) {
    fail("surfaceSpeeds", "Must be true, false or an object of the values to replace", TypeError);
  }
  const names = new Set();
  for (const [name, value] of Object.entries(x)) {
    // as the other packages have them too: very_bad
    const known = name.replace(/_([a-z])/g, (_, c) => c.toUpperCase());
    if (![...SURFACE_FACTORS, ...SMOOTHNESS_SPEEDS].includes(known)) {
      throw new RangeError(`'surfaceSpeeds' has no value named "${name}": the names are ${[...SURFACE_FACTORS, ...SMOOTHNESS_SPEEDS].join(", ")}.`);
    }
    if (names.has(known)) throw new RangeError(`'surfaceSpeeds' has "${known}" more than once.`);
    names.add(known);
    const isFactor = SURFACE_FACTORS.includes(known);
    if (typeof value !== "number" || !(value > 0) || (isFactor && value > 1)) {
      throw new RangeError(`'surfaceSpeeds': ${name} must be ${isFactor ? "a factor above 0 and up to 1" : "a speed above 0 km/h"}, not ${value}.`);
    }
  }
  return [[...names].map(snakeCase), Float64Array.from(Object.values(x))];
}

/**
 * Build a transport network from an OpenStreetMap extract (`pbf`), zero
 * or more GTFS feeds and an optional elevation raster (`tif`);
 * `streetNames` keeps the names of the streets, for `streetEdges()`, and
 * `carHierarchy` a hierarchy of the car trips, which makes them faster;
 * `carOnly` keeps only what a car needs; `roadFeatures` marks the tolls,
 * ferries and unpaved streets, and `surfaceSpeeds` slows cars down by the
 * surface of the streets.
 */
export async function buildNetwork(input) {
  if (input === null || typeof input !== "object") fail("input", "Must be an object {pbf, gtfs}", TypeError);
  const o = optionsObject(input, "input");
  for (const k of Object.keys(o)) {
    if (!["pbf", "gtfs", "tif", "elevation", "streetNames", "carHierarchy", "carOnly", "roadFeatures", "surfaceSpeeds", "onWarning", "nThreads", "useWorkers"].includes(k)) throw new TypeError(`unknown option '${k}'`);
  }
  const warn = warner(o);
  const pbf = bytesOf(o.pbf, "pbf");
  const gtfs = o.gtfs === undefined || o.gtfs === null ? [] : o.gtfs;
  if (!Array.isArray(gtfs)) fail("gtfs", "Must be an array of {name, data}", TypeError);
  const feeds = gtfs.map((f, i) => {
    if (f === null || typeof f !== "object") fail(`gtfs[${i}]`, "Must be an object {name, data}", TypeError);
    assertString(f.name, `gtfs[${i}].name`);
    return [f.name, bytesOf(f.data, `gtfs[${i}].data`)];
  });
  const names = feeds.map((f) => f[0]);
  if (new Set(names).size < names.length) fail("gtfs", "Feed names must be distinct");
  const tif = o.tif === undefined || o.tif === null ? undefined : bytesOf(o.tif, "tif");
  // the elevation model; without a raster, "NONE"
  let elevation = o.elevation === undefined ? "TOBLER" : o.elevation;
  assertString(elevation, "elevation");
  elevation = elevation.toUpperCase();
  const validElevation = ["TOBLER", "MINETTI", "NONE"];
  if (!validElevation.includes(elevation)) {
    throw new Error(`Invalid value for 'elevation': "${elevation}". Must be one of: ${validElevation.map((v) => `"${v}"`).join(", ")}.`);
  }
  if (tif === undefined) elevation = "NONE";
  const streetNames = o.streetNames === undefined ? false : o.streetNames;
  assertFlag(streetNames, "streetNames");
  const carHierarchy = o.carHierarchy === undefined ? false : o.carHierarchy;
  assertFlag(carHierarchy, "carHierarchy");
  const carOnly = o.carOnly === undefined ? false : o.carOnly;
  assertFlag(carOnly, "carOnly");
  const roadFeatures = o.roadFeatures === undefined ? false : o.roadFeatures;
  assertFlag(roadFeatures, "roadFeatures");
  const surfaceSpeeds = surfaceSpeedsArg(o.surfaceSpeeds === undefined ? false : o.surfaceSpeeds);
  const threads = await buildThreads(o);
  const useWorkers = o.useWorkers === undefined ? o.nThreads !== undefined && whole(o.nThreads) !== 1 : o.useWorkers;
  assertFlag(useWorkers, "useWorkers");
  if (!useWorkers && threads > 1) fail("useWorkers", "Must be true when nThreads is not 1");
  await init();
  let network;
  if (!useWorkers) {
    let raw;
    try {
      raw = RawNetwork.build(pbf, feeds, tif, elevation, streetNames, carHierarchy, carOnly, roadFeatures, ...surfaceSpeeds);
    } catch (e) {
      throw engineError(e);
    }
    network = new Network(PRIVATE, raw, null, tif !== undefined);
  } else {
    const pool = new Pool(threads, wasmModule, {
      pbf: shareBytes(pbf),
      feeds: feeds.map(([n, b]) => [n, shareBytes(b)]),
      tif: tif === undefined ? undefined : shareBytes(tif),
      elevation,
      streetNames,
      carHierarchy,
      carOnly,
      roadFeatures,
      surfaceSpeeds,
    });
    try {
      await pool.ready;
    } catch (e) {
      pool.close();
      throw engineError(e);
    }
    network = new Network(PRIVATE, null, pool, tif !== undefined);
  }
  return warned(network, warn);
}

/**
 * Read a network from the bytes that `network.toBytes()` gave (or that
 * another package of peabiru saved), in a fraction of the time of
 * building it. Those saved with `mappable` are used where they are, in the
 * copy that the WebAssembly module takes.
 */
export async function loadNetwork(bytes, options) {
  const saved = bytesOf(bytes, "bytes");
  const o = optionsObject(options);
  for (const k of Object.keys(o)) {
    if (!["onWarning", "nThreads", "useWorkers"].includes(k)) throw new TypeError(`unknown option '${k}'`);
  }
  const warn = warner(o);
  const threads = await buildThreads(o);
  const useWorkers = o.useWorkers === undefined ? o.nThreads !== undefined && whole(o.nThreads) !== 1 : o.useWorkers;
  assertFlag(useWorkers, "useWorkers");
  if (!useWorkers && threads > 1) fail("useWorkers", "Must be true when nThreads is not 1");
  await init();
  let network;
  if (!useWorkers) {
    const raw = RawNetwork.from_saved(saved);
    network = new Network(PRIVATE, raw, null, raw.has_tif());
  } else {
    const pool = new Pool(threads, wasmModule, { saved: shareBytes(saved) });
    try {
      await pool.ready;
    } catch (e) {
      pool.close();
      throw e;
    }
    network = new Network(PRIVATE, null, pool, pool.slots[0].hasTif);
  }
  return warned(network, warn);
}

/**
 * Check all of the bytes of a saved network, of any format: rejects with an
 * error that says what is wrong with them.
 */
export async function verifyNetwork(bytes) {
  const saved = bytesOf(bytes, "bytes");
  await init();
  RawNetwork.verify_saved(saved);
}

// ---------------------------------------------------------------------------
// Routing

function ids(idx, idList) {
  const out = new Array(idx.length);
  for (let k = 0; k < idx.length; k++) out[k] = idList[idx[k]];
  return out;
}

/** One typed array from the arrays of the shares of the origins, in order. */
function concat(arrays) {
  if (arrays.length === 1) return arrays[0];
  let n = 0;
  for (const a of arrays) n += a.length;
  const out = new arrays[0].constructor(n);
  let at = 0;
  for (const a of arrays) {
    out.set(a, at);
    at += a.length;
  }
  return out;
}

/**
 * The columns of the shares of the origins as one result: column 0 holds
 * origin indices, which each share counts from its own first origin.
 */
function merge(parts, ncols = parts[0].result.length) {
  for (const { offset, result } of parts) {
    if (offset === 0) continue;
    const from = result[0];
    for (let i = 0; i < from.length; i++) from[i] += offset;
  }
  const out = [];
  for (let c = 0; c < ncols; c++) out.push(concat(parts.map((p) => p.result[c])));
  return out;
}

/** merge() for expanded matrices, whose routes are codes into each share's own levels. */
function mergeExpanded(parts) {
  const CODES = 11;
  if (parts.length === 1) return parts[0].result;
  const levels = [];
  const index = new Map();
  for (const { result } of parts) {
    const local = result[CODES + 1].map((r) => {
      let k = index.get(r);
      if (k === undefined) {
        k = levels.length;
        levels.push(r);
        index.set(r, k);
      }
      return k;
    });
    const codes = result[CODES];
    for (let i = 0; i < codes.length; i++) if (codes[i] >= 0) codes[i] = local[codes[i]];
  }
  const out = merge(parts, CODES + 1);
  out.push(levels);
  return out;
}

/**
 * Travel-time matrix between origins and destinations.
 */
export async function travelTimeMatrix(network, origins, destinations, options) {
  const opt = withDefaults(options, {}, [...COMMON, "departureDatetime", "timeWindow", "percentiles", "fareStructure", "maxFare"]);
  const warn = warner(opt);
  let o = pointsInput(origins, "origins", warn);
  let d = pointsInput(destinations, "destinations", warn);
  destinationIds(d);
  const modeList = assignMode(opt.mode, opt.modeEgress);
  const departure = assignDeparture(opt.departureDatetime, modeList);
  assertNetwork(network);
  if (modeList.transit) await checkTransitAvailabilityOnDate(network, departure, warn, opt.signal);
  // walking alone with more origins than
  // destinations routes from the destinations, unless the network was
  // built with an elevation raster (given, whatever the elevation model)
  const swapped = !modeList.transit && modeList.directModes === "WALK" && o.length > d.length && !network._hasTif;
  if (swapped) [o, d] = [d, o];
  const lim = streetLimits(opt, modeList);
  opt.timeWindow = assertCount(opt.timeWindow, "timeWindow", true);
  const pcts = assignPercentiles(opt.percentiles);
  const seed = commonChecks(opt);
  checkMcDraws(opt.drawsPerMinute, opt.timeWindow, opt.fareStructure !== null && opt.fareStructure !== undefined);
  const fares = await fareArg(opt.fareStructure, opt.maxFare, network, opt.signal);
  checkOutputDir(opt.outputDir);
  const scenario = scenarioSpec(opt, network, warn);

  let cols;
  if (modeList.transit) {
    const parts = await network._route(
      "transit_ttm", o,
      (olat, olon) => [
        olat, olon, d.lat, d.lon, modeList.transitMode, modeList.accessMode, modeList.egressMode,
        opt.bikeSpeed, Math.round(opt.maxLts), lim.bike, lim.car, departure.yyyymmdd, departure.seconds, Math.round(opt.timeWindow),
        Int32Array.from(pcts), lim.walk, lim.trip, opt.walkSpeed, Math.round(opt.maxRides),
        Math.round(opt.drawsPerMinute), mcSeed(seed, opt, fares), scenario, fares, opt.maxFare,
      ],
      opt.nThreads, opt.signal,
    );
    cols = merge(parts);
  } else {
    const parts = await network._route(
      "street_ttm", o,
      (olat, olon) => [olat, olon, d.lat, d.lon, modeList.directModes, opt.walkSpeed, opt.bikeSpeed, Math.round(opt.maxLts), lim.trip, scenario],
      opt.nThreads, opt.signal,
    );
    const [from, to, tt] = merge(parts);
    // a street mode has one travel time, reported for every percentile
    cols = [from, to, ...pcts.map((_, k) => (k === 0 ? tt : tt.slice()))];
  }
  const [from, to] = cols;
  const out = swapped
    ? { from_id: ids(to, d.ids), to_id: ids(from, o.ids) }
    : { from_id: ids(from, o.ids), to_id: ids(to, d.ids) };
  pcts.forEach((p, k) => {
    const t = cols[2 + k];
    // travel times beyond the trip limit become NA
    for (let i = 0; i < t.length; i++) if (t[i] > lim.trip) t[i] = NA_INT32;
    out[`travel_time_p${pad(p)}`] = t;
  });
  return out;
}

// ---------------------------------------------------------------------------
// Fare structures

const FARE_TYPE_COLS = ["type", "unlimited_transfers", "allow_same_route_transfer", "use_route_fare", "fare"];
const FARE_TRANSFER_COLS = ["first_leg", "second_leg", "fare"];
const FARE_ROUTE_COLS = ["agency_id", "agency_name", "route_id", "route_short_name", "route_long_name", "mode", "route_fare", "fare_type"];
const FARE_ELEMENTS = [
  "max_discounted_transfers", "transfer_time_allowance", "fare_cap", "fares_per_type", "fares_per_transfer", "fares_per_route", "debug_settings",
];

/** The core's flat object as a fare structure (tables as objects of columns). */
function fareFromCore(c) {
  return {
    max_discounted_transfers: c.max_discounted_transfers,
    transfer_time_allowance: c.transfer_time_allowance,
    fare_cap: c.fare_cap,
    fares_per_type: Object.fromEntries(FARE_TYPE_COLS.map((k) => [k, c[k]])),
    fares_per_transfer: { first_leg: c.first_leg, second_leg: c.second_leg, fare: c.transfer_fare },
    fares_per_route: Object.fromEntries(FARE_ROUTE_COLS.map((k) => [k, c[k]])),
    debug_settings: { output_file: c.output_file, trip_info: c.trip_info },
  };
}

/** A table's column as an array (null for missing), or []. */
function fareColumn(table, key) {
  const v = table[key];
  if (v === undefined) return [];
  return Array.from(v, (x) => (x === undefined || (typeof x === "number" && Number.isNaN(x)) ? null : x));
}

/** A fare structure as the core's flat object. */
function fareToCore(fs) {
  const t = fs.fares_per_type, tr = fs.fares_per_transfer, r = fs.fares_per_route;
  const num = (x) => (x === null || x === undefined ? NaN : Number(x));
  return {
    max_discounted_transfers: num(fs.max_discounted_transfers),
    transfer_time_allowance: num(fs.transfer_time_allowance),
    fare_cap: num(fs.fare_cap),
    ...Object.fromEntries(FARE_TYPE_COLS.map((k) => [k, fareColumn(t, k)])),
    first_leg: fareColumn(tr, "first_leg"),
    second_leg: fareColumn(tr, "second_leg"),
    transfer_fare: fareColumn(tr, "fare"),
    ...Object.fromEntries(FARE_ROUTE_COLS.map((k) => [k, fareColumn(r, k)])),
    output_file: String(fs.debug_settings.output_file),
    trip_info: String(fs.debug_settings.trip_info),
  };
}

/** The checks of a fare structure: the element names here, the values and tables in the core. */
function assertFareStructure(fs) {
  if (fs === null || typeof fs !== "object" || Array.isArray(fs)) fail("fareStructure", "Must be of type 'list'", TypeError);
  if ("type" in fs) unsupported("A fare structure with a 'type' (a named fare calculator instead of fare rules)");
  const names = Object.keys(fs).sort();
  if (names.join() !== [...FARE_ELEMENTS].sort().join()) {
    fail("names(fareStructure)", `Must have exactly the names {'${FARE_ELEMENTS.join("','")}'}`);
  }
  for (const n of ["max_discounted_transfers", "transfer_time_allowance", "fare_cap"]) {
    assertNumber(fs[n], `fareStructure$${n}`, { lower: 0 });
  }
  const known = { fares_per_type: FARE_TYPE_COLS, fares_per_transfer: FARE_TRANSFER_COLS, fares_per_route: FARE_ROUTE_COLS };
  for (const [n, cols] of Object.entries(known)) {
    if (fs[n] === null || typeof fs[n] !== "object") fail(`fareStructure$${n}`, "Must be an object of columns", TypeError);
    // a column that is not one of the table's is an error
    const extra = Object.keys(fs[n]).filter((k) => !cols.includes(k));
    if (extra.length) throw new RangeError(`fareStructure$${n} has column(s) peabiru cannot read: ${extra.join(", ")}.`);
  }
  const ds = fs.debug_settings;
  if (ds === null || typeof ds !== "object" || Object.keys(ds).sort().join() !== "output_file,trip_info") {
    fail("fareStructure$debug_settings", "Must have exactly the names {'output_file','trip_info'}");
  }
  assertString(ds.output_file, "fareStructure$debug_settings$output_file");
  assertString(ds.trip_info, "fareStructure$debug_settings$trip_info");
}

/**
 * fareStructure and maxFare: the structure checked and read in for the
 * network's routes whatever the modes; a finite
 * maxFare needs a structure. Resolves to the core's flat object, or null.
 */
async function fareArg(fareStructure, maxFare, network, signal) {
  let core = null;
  if (fareStructure !== null && fareStructure !== undefined) {
    assertFareStructure(fareStructure);
    core = fareToCore(fareStructure);
    await network._one("fare_check", [core], signal);
  }
  assertNumber(maxFare, "maxFare", { lower: 0 });
  if (Number.isFinite(maxFare) && core === null) {
    throw new RangeError(
      `'maxFare' requires a 'fareStructure'. 'maxFare' is ${rNum(maxFare)} but 'fareStructure' is null, so no fares are calculated and the limit would be ignored. Pass a fare structure (see 'setupFareStructure()') or leave 'maxFare' as Infinity.`,
    );
  }
  return core;
}

/**
 * The Monte Carlo draws: with McRAPTOR (a fare structure, or the
 * alternatives of detailedItineraries()), the draws R5 cannot sample are
 * rejected.
 */
function checkMcDraws(drawsPerMinute, timeWindow, mcraptor) {
  if (!mcraptor) return;
  const dpm = Math.round(drawsPerMinute);
  const draws = timeWindow * dpm;
  if (draws === 200) {
    throw new RangeError(
      `A 'timeWindow' of ${timeWindow} minutes with ${dpm} draw(s) per minute gives exactly 200 Monte Carlo draws, which the multi-criteria router does not accept. Use a slightly different 'timeWindow', e.g. ${timeWindow + 1}.`,
    );
  }
  const m = Math.floor(60 / dpm);
  const mu = (m - 1) / 2 + Math.floor(m / 2);
  const span = 60 * timeWindow;
  let p = 0;
  if (m >= 2) {
    const sd = Math.sqrt((span * (m * m - 1)) / 12 / mu ** 3);
    const z = ((span - (m - 1) / 2) / mu + 1 - draws) / sd;
    p = Math.exp((-z * z) / 2) / Math.sqrt(2 * Math.PI) / sd;
  }
  if (p < 5e-5) {
    throw new RangeError(
      `'drawsPerMinute' = ${dpm} with a 'timeWindow' of ${timeWindow} minutes is not supported with a 'fareStructure'. The multi-criteria router cannot sample this many departure times and could run indefinitely. Use a lower 'drawsPerMinute' or a shorter 'timeWindow'.`,
    );
  }
}

/**
 * A fare structure to start from: every route, fare type and transfer
 * between two types costs `baseFare` (read as a 32-bit float, the number
 * type for fares), with one fare type per mode (`by: "MODE"`), per agency
 * (`"AGENCY_ID"`, `"AGENCY_NAME"`) or one for all routes (`"GENERIC"`).
 */
export async function setupFareStructure(network, baseFare, options = {}) {
  const o = optionsObject(options);
  for (const k of Object.keys(o)) {
    if (!["by", "debugPath", "debugInfo"].includes(k)) throw new TypeError(`unknown option '${k}'`);
  }
  assertNetwork(network);
  cm.assert(cm.checkNumeric(baseFare, { lower: 0, len: 1, anyMissing: false }), "baseFare");
  const options_ = ["MODE", "AGENCY_ID", "AGENCY_NAME", "GENERIC"];
  let by = o.by === undefined ? "MODE" : o.by;
  // toupper(by): null and [] are character(0)
  if (new Vec(by).length <= 1) by = cm.upperOne(by);
  cm.assertAnd("by", cm.checkString(by), () => cm.checkNames(by, { subsetOf: options_ }));
  let debugPath = o.debugPath === undefined ? null : o.debugPath;
  let debugInfo = o.debugInfo === undefined ? null : o.debugInfo;
  if (debugPath !== null) {
    assertString(debugPath, "debugPath");
    if (!debugPath.endsWith(".csv")) fail("debugPath", "Must comply to pattern '\\.csv$'");
  }
  if (debugPath === null && debugInfo !== null) throw new RangeError("Please specify a file to write debug info to with 'debugPath'.");
  if (debugPath !== null && debugInfo === null) debugInfo = "ROUTE";
  if (debugInfo !== null) {
    assertString(debugInfo, "debugInfo");
    debugInfo = debugInfo.toUpperCase();
    if (!["MODE", "ROUTE", "MODE_ROUTE"].includes(debugInfo)) {
      fail("debugInfo", `Must be a subset of {'MODE','ROUTE','MODE_ROUTE'}, but has additional elements {'${debugInfo}'}`);
    }
  }
  const fs = fareFromCore(await network._one("fare_setup", [baseFare, by]));
  fs.debug_settings = debugPath !== null ? { output_file: debugPath, trip_info: debugInfo } : { output_file: "", trip_info: "MODE" };
  return fs;
}

/**
 * A fare structure read from the bytes of a `.zip` file (encoding "UTF-8", "unknown" or "Latin-1").
 */
export function readFareStructure(bytes, encoding = "UTF-8") {
  needInit();
  const b = bytesOf(bytes, "bytes");
  if (!["unknown", "UTF-8", "Latin-1"].includes(encoding)) {
    fail("encoding", `Must be a subset of {'unknown','UTF-8','Latin-1'}, but has additional elements {'${encoding}'}`);
  }
  return fareFromCore(rawFareRead(b, encoding));
}

/**
 * The bytes of a fare structure `.zip` file: five CSV files, deflated.
 */
export function writeFareStructure(fareStructure) {
  needInit();
  assertFareStructure(fareStructure);
  return rawFareWrite(fareToCore(fareStructure));
}

/**
 * The Pareto frontier of travel time and fare between origins and
 * destinations.
 */
export async function paretoFrontier(network, origins, destinations, options) {
  const opt = withDefaults(
    options,
    // on foot and by public transport by default
    { mode: ["WALK", "TRANSIT"], fareStructure: null, fareCutoffs: null },
    [...COMMON.filter((k) => !["mode", "drawsPerMinute", "newCarspeeds", "carspeedScale", "newLts"].includes(k)), "departureDatetime", "timeWindow", "percentiles"],
  );
  if (opt.fareStructure === null || opt.fareStructure === undefined) {
    throw new RangeError("'fareStructure' is required. Create one with setupFareStructure() or readFareStructure().");
  }
  if (opt.fareCutoffs === null || opt.fareCutoffs === undefined) {
    throw new RangeError("'fareCutoffs' is required. Pass the monetary cutoffs of the frontier, e.g. the fares of your 'fareStructure'.");
  }
  const warn = warner(opt);
  const o = pointsInput(origins, "origins", warn);
  const d = pointsInput(destinations, "destinations", warn);
  destinationIds(d);
  const modeList = assignMode(opt.mode, opt.modeEgress);
  const departure = assignDeparture(opt.departureDatetime, modeList);
  assertNetwork(network);
  if (modeList.transit) await checkTransitAvailabilityOnDate(network, departure, warn, opt.signal);
  const lim = streetLimits(opt, modeList);
  opt.timeWindow = assertCount(opt.timeWindow, "timeWindow", true);
  const pcts = assignPercentiles(opt.percentiles);
  checkMcDraws(1, opt.timeWindow, modeList.transit);
  const seed = commonChecks({ ...opt, drawsPerMinute: 1 });
  const core = await fareArg(opt.fareStructure, Infinity, network, opt.signal);
  checkOutputDir(opt.outputDir);
  cm.assert(cm.checkNumeric(opt.fareCutoffs, { lower: 0, anyMissing: false, minLen: 1, unique: true }), "fareCutoffs");
  const cutoffs = new Vec(opt.fareCutoffs).values;
  const parts = await network._route(
    "pareto", o,
    (olat, olon) => [
      olat, olon, d.lat, d.lon, modeList.accessMode, modeList.transit ? modeList.transitMode : "",
      modeList.transit ? modeList.egressMode : modeList.accessMode, departure.yyyymmdd, departure.seconds,
      Math.round(opt.timeWindow), Int32Array.from(pcts), lim.walk, lim.bike, lim.car, lim.trip, opt.walkSpeed,
      opt.bikeSpeed, Math.round(opt.maxLts), Math.round(opt.maxRides), mcSeed(seed, opt, core), core, Float64Array.from(cutoffs),
    ],
    opt.nThreads, opt.signal,
  );
  const [from, to, percentile, tt, cost] = merge(parts);
  for (let i = 0; i < tt.length; i++) if (tt[i] > lim.trip) tt[i] = NA_INT32;
  return { from_id: ids(from, o.ids), to_id: ids(to, d.ids), percentile, travel_time: tt, monetary_cost: cost };
}

const DECAY_FUNCTIONS = ["step", "exponential", "fixed_exponential", "linear", "logistic"];

/** The decay function and its value, checked. */
function assignDecay(fun, value) {
  assertString(fun, "decayFunction");
  if (!DECAY_FUNCTIONS.includes(fun)) fail("decayFunction", `Names must be a subset of {${DECAY_FUNCTIONS.map((f) => `'${f}'`).join(",")}}, but has additional elements {'${fun}'}`);
  assertNumber(value, "decayValue", { finite: true, nullOk: true });
  const none = value === null || value === undefined;
  if (!none && (fun === "step" || fun === "exponential")) {
    throw new RangeError(`Assertion on decayValue failed: must be null when decayFunction is ${fun}.`);
  }
  if (none && ["fixed_exponential", "linear", "logistic"].includes(fun)) {
    throw new RangeError(`Assertion on decayValue failed: must not be null when decayFunction is ${fun}.`);
  }
  if (fun === "fixed_exponential" && (value <= 0 || value >= 1)) {
    throw new RangeError("Assertion on decayValue failed: must be a number between 0 and 1 (exclusive) when decayFunction is fixed_exponential.");
  }
  if ((fun === "logistic" || fun === "linear") && (fun === "linear" ? whole(value) : value) < 1) {
    throw new RangeError(`Assertion on decayValue failed: must be a number greater than or equal to 1 when decayFunction is ${fun}.`);
  }
  // R5 takes the linear width as whole minutes, under one hour
  if (fun === "linear") [value] = assertIntegerish(value, "decayValue", { lower: 1, upper: 59 });
  // the placeholder 0 when there is no decay value (R5 ignores it)
  return none ? 0 : value;
}

/** The cutoffs: ascending, or the placeholder 0 for fixed_exponential. */
function assignCutoffs(cutoffs, fun) {
  const v = assertIntegerish(cutoffs, "cutoffs", { lower: 1, upper: 120, minLen: 1, maxLen: 12, unique: true, nullOk: true });
  if (v !== null && fun === "fixed_exponential") {
    throw new RangeError(`Assertion on cutoffs failed: must be null when decayFunction is ${fun}.`);
  }
  if (v === null && fun !== "fixed_exponential") {
    throw new RangeError(`Assertion on cutoffs failed: must not be null when decayFunction is ${fun}.`);
  }
  return v === null ? [0] : v.sort((a, b) => a - b);
}

/** The opportunity columns: numeric, NA counted as 0. */
function opportunityColumns(d, colnames, warn) {
  cm.assert(cm.checkCharacter(colnames, { minLen: 1, unique: true, anyMissing: false }), "opportunitiesColnames");
  const names = new Vec(colnames).values;
  const flat = new Float64Array(names.length * d.length);
  const missing = names.filter((c) => (Array.isArray(d.points) ? d.length > 0 && !(c in (d.points[0] || {})) : d.points[c] === undefined));
  if (missing.length) {
    fail("destinations", `Names must include the elements {${names.map((c) => `'${c}'`).join(",")}}, but is missing elements {${missing.map((c) => `'${c}'`).join(",")}}`);
  }
  names.forEach((c, k) => {
    const col = column(d.points, c);
    if (col === null || typeof col !== "object" || col.length !== d.length) fail(c, "Must be of type 'numeric'", TypeError);
    let na = 0;
    for (let i = 0; i < d.length; i++) {
      let v = col[i];
      if (v === null || v === undefined) v = NaN;
      else if (typeof v !== "number") fail(c, "Must be of type 'numeric'", TypeError);
      if (v === Infinity || v === -Infinity) fail(c, "Must be finite");
      if (Number.isNaN(v)) {
        na++;
        v = 0;
      }
      flat[k * d.length + i] = v;
    }
    if (na) warn(`'${c}' has ${na} missing value(s), treated as 0.`);
  });
  return { names, flat };
}

/** Access to opportunities. */
export async function accessibility(network, origins, destinations, options) {
  const opt = withDefaults(
    options,
    { opportunitiesColnames: "opportunities", decayFunction: "step", cutoffs: null, decayValue: null },
    [...COMMON, "departureDatetime", "timeWindow", "percentiles", "fareStructure", "maxFare"],
  );
  const warn = warner(opt);
  assertNetwork(network);
  const o = pointsInput(origins, "origins", warn);
  const d = pointsInput(destinations, "destinations", warn);
  destinationIds(d);
  const opp = opportunityColumns(d, opt.opportunitiesColnames, warn);
  const modeList = assignMode(opt.mode, opt.modeEgress);
  const departure = assignDeparture(opt.departureDatetime, modeList);
  if (modeList.transit) await checkTransitAvailabilityOnDate(network, departure, warn, opt.signal);
  const fun = opt.decayFunction;
  const value = assignDecay(fun, opt.decayValue);
  const cutoffs = assignCutoffs(opt.cutoffs, fun);
  opt.maxTripDuration = whole(opt.maxTripDuration);
  assertNumber(opt.maxTripDuration, "maxTripDuration", { lower: 1, finite: true });
  if (opt.cutoffs !== null && opt.cutoffs !== undefined) {
    const top = Math.max(...cutoffs);
    if (opt.maxTripDuration < top) throw new RangeError("'maxTripDuration' cannot be shorter than 'max(cutoffs)'");
    // only the step function ignores trips longer than the cutoffs
    if (fun === "step") opt.maxTripDuration = top;
  }
  const lim = streetLimits(opt, modeList);
  opt.timeWindow = assertCount(opt.timeWindow, "timeWindow", true);
  const pcts = assignPercentiles(opt.percentiles);
  const seed = commonChecks(opt);
  checkMcDraws(opt.drawsPerMinute, opt.timeWindow, opt.fareStructure !== null && opt.fareStructure !== undefined);
  const fares = await fareArg(opt.fareStructure, opt.maxFare, network, opt.signal);
  checkOutputDir(opt.outputDir);
  const scenario = scenarioSpec(opt, network, warn);

  const parts = await network._route(
    "accessibility", o,
    (olat, olon) => [
      olat, olon, d.lat, d.lon, opp.flat, opp.names.length,
      modeList.directModes, modeList.transitMode, modeList.egressMode, fun, value, Int32Array.from(cutoffs),
      Int32Array.from(pcts), departure.yyyymmdd, departure.seconds, Math.round(opt.timeWindow), lim.walk,
      lim.bike, lim.car, lim.trip, opt.walkSpeed, opt.bikeSpeed, Math.round(opt.maxLts), Math.round(opt.maxRides),
      Math.round(opt.drawsPerMinute), mcSeed(seed, opt, fares), scenario, fares, opt.maxFare,
    ],
    opt.nThreads, opt.signal,
  );
  // one block of rows per origin: the shares follow one another
  const values = concat(parts.map((p) => p.result));
  // one row per origin, opportunity, percentile and cutoff, in that order
  const [nk, np, nc] = [opp.names.length, pcts.length, cutoffs.length];
  const n = values.length;
  const out = {
    id: new Array(n),
    opportunity: new Array(n),
    percentile: new Int32Array(n),
    cutoff: new Int32Array(n),
    accessibility: values,
  };
  let r = 0;
  for (let i = 0; i < o.length; i++) {
    for (let k = 0; k < nk; k++) {
      for (let p = 0; p < np; p++) {
        for (let c = 0; c < nc; c++, r++) {
          out.id[r] = o.ids[i];
          out.opportunity[r] = opp.names[k];
          out.percentile[r] = pcts[p];
          out.cutoff[r] = cutoffs[c];
        }
      }
    }
  }
  if (fun === "fixed_exponential") delete out.cutoff;
  return out;
}

// ---------------------------------------------------------------------------
// Facility location

const LOCATION_MODELS = ["max_cover", "set_cover", "p_median", "p_center"];
// the options of travelTimeMatrix() a location function passes on
const LOCATION_ROUTING = [
  ...COMMON.filter((k) => k !== "outputDir" && k !== "maxTripDuration"),
  "departureDatetime", "timeWindow", "fareStructure", "maxFare",
];

/** The points of a location function: routed points, or only their ids. */
function locationPoints(points, name, warn, routed) {
  if (routed) return { ...pointsInput(points, name, warn), coords: true };
  if (points === null || typeof points !== "object") {
    fail(name, "Must be an object of columns {id} or an array of {id} objects", TypeError);
  }
  const idCol = column(points, "id");
  if (idCol === undefined || idCol === null) fail(name, "Names must include the element 'id'");
  const ids = Array.from(idCol, (v) => (v === null || v === undefined ? null : String(v)));
  if (new Set(ids).size !== ids.length) throw new RangeError(`\`${name}\` must not contain duplicated ids.`);
  return { ids, points, length: ids.length, coords: false };
}

/**
 * The capacity of every site of the table (the existing facilities, then
 * the candidates) from a number or the name of a column; empty for null.
 */
function locationCapacity(capacity, existing, candidates, model) {
  if (capacity === null || capacity === undefined) return new Float64Array(0);
  if (model !== "max_cover") {
    throw new RangeError(`Assertion on capacity failed: must be null when model is ${model} (only max_cover has capacities).`);
  }
  const tables = [["existing", existing], ["candidates", candidates]].filter(([, t]) => t !== null);
  if (typeof capacity === "string") {
    const parts = tables.map(([name, t]) => {
      const x = locationWeights(t, capacity, name, "capacity");
      if (x.some((v) => v <= 0)) throw new RangeError(`Assertion on '${name}.${capacity}' failed: Must be greater than 0.`);
      return x;
    });
    return Float64Array.from(parts.flatMap((x) => Array.from(x)));
  }
  assertNumber(capacity, "capacity", { lower: 0, finite: true });
  if (capacity <= 0) fail("capacity", "Must be greater than 0");
  return new Float64Array(tables.reduce((n, [, t]) => n + t.length, 0)).fill(capacity);
}

/** The weight column of a set of points, or 1 each without one. */
function locationWeights(p, colname, name, arg) {
  const w = new Float64Array(p.length).fill(1);
  if (colname === null || colname === undefined) return w;
  if (typeof colname !== "string") fail(arg, "Must be of type 'string'", TypeError);
  const col = column(p.points, colname);
  const absent = col === undefined || col === null || typeof col !== "object" || col.length !== p.length ||
    (Array.isArray(p.points) && p.length > 0 && col.every((v) => v === undefined));
  if (absent) throw new RangeError(`'${name}' has no column '${colname}' (the ${arg} option).`);
  for (let i = 0; i < p.length; i++) {
    const v = col[i];
    if (typeof v !== "number" || !Number.isFinite(v) || v < 0) {
      throw new RangeError(`Assertion on '${name}.${colname}' failed: Must be finite and not negative, with no missing values.`);
    }
    w[i] = v;
  }
  return w;
}

/**
 * The reachable pairs (row, column, minutes) of the table the location
 * models work on: from `travelTimes` when given, else routed from the
 * demand points to the sites.
 */
async function locationPairs(network, rows, cols, opt, maxTripDuration, routed, fn) {
  const key = `travel_time_p${pad(opt.percentile)}`;
  let table = opt.travelTimes;
  if (routed) {
    // the points were checked, and warned about, already
    const routing = { percentiles: opt.percentile, maxTripDuration, signal: opt.signal, onWarning: () => {} };
    for (const k of LOCATION_ROUTING) routing[k] = opt[k];
    table = await travelTimeMatrix(
      network, { id: rows.ids, lon: rows.lon, lat: rows.lat }, { id: cols.ids, lon: cols.lon, lat: cols.lat }, routing,
    );
  } else if (table === null || typeof table !== "object") {
    fail("travelTimes", "Must be an object of columns or an array of row objects", TypeError);
  }
  const has = (col) => col !== undefined && col !== null && !(Array.isArray(table) && table.length > 0 && col.every((v) => v === undefined));
  const from = column(table, "from_id");
  const to = column(table, "to_id");
  const minutesOf = [key, "travel_time", "distance"].find((c) => has(column(table, c)));
  const minutes = minutesOf === undefined ? undefined : column(table, minutesOf);
  if (!has(from) || !has(to) || !has(minutes)) {
    throw new RangeError(`'travelTimes' must have the columns 'from_id', 'to_id' and '${key}' (or 'travel_time').`);
  }
  sameLengths(table, ["from_id", "to_id", minutesOf], "travelTimes");
  const text = (v) => (v === null || v === undefined ? null : String(v));
  const rowOf = new Map(rows.ids.map((id, i) => [id, i]));
  const colOf = new Map(cols.ids.map((id, i) => [id, i]));
  const n = from.length;
  const pi = new Int32Array(n);
  const pj = new Int32Array(n);
  const pt = new Float64Array(n);
  let k = 0;
  let joined = 0;
  for (let r = 0; r < n; r++) {
    const i = rowOf.get(text(from[r]));
    const j = colOf.get(text(to[r]));
    if (i === undefined || j === undefined) continue;
    joined++;
    const t = minutes[r];
    if (typeof t !== "number" || !Number.isFinite(t) || t === NA_INT32) continue;
    pi[k] = i;
    pj[k] = j;
    pt[k] = t;
    k++;
  }
  if (n > 0 && joined === 0) {
    throw new RangeError(`${fn}(): no row of 'travelTimes' joins a demand point ('from_id') to a site ('to_id').`);
  }
  return [pi.slice(0, k), pj.slice(0, k), pt.slice(0, k)];
}

/** Whether a location function routes (true) or takes `travelTimes`. */
function locationSource(network, options, fn) {
  const o = optionsObject(options);
  if (o.travelTimes !== undefined && o.travelTimes !== null) {
    const given = LOCATION_ROUTING.filter((k) => o[k] !== undefined);
    if (given.length) throw new TypeError(`${fn}() got routing options with 'travelTimes': ${given.join(", ")}.`);
    needInit();
    return false;
  }
  if (network === null || network === undefined) throw new RangeError(`${fn}() needs a network or a table of 'travelTimes'.`);
  assertNetwork(network);
  return true;
}

/** The id (and coordinates) columns of a table of points, or of some rows. */
function locationColumns(p, rows) {
  const out = { id: rows ? Array.from(rows, (i) => p.ids[i]) : p.ids.slice() };
  if (p.coords) {
    out.lon = rows ? Float64Array.from(rows, (i) => p.lon[i]) : Float64Array.from(p.lon);
    out.lat = rows ? Float64Array.from(rows, (i) => p.lat[i]) : Float64Array.from(p.lat);
  }
  return out;
}

/** Where to open new facilities. */
export async function locateFacilities(network, demand, candidates, options) {
  const fn = "locateFacilities";
  const routed = locationSource(network, options, fn);
  const opt = withDefaults(
    options,
    {
      existing: null, model: "max_cover", nFacilities: 1, cutoff: null, demandColname: null, percentile: 50,
      maxTripDuration: null, travelTimes: null, swap: true, minGain: 0, coverage: 1, capacity: null, unreachableTime: null,
    },
    LOCATION_ROUTING,
  );
  const warn = warner(opt);
  assertString(opt.model, "model");
  if (!LOCATION_MODELS.includes(opt.model)) {
    fail("model", `Must be element of set {${LOCATION_MODELS.map((m) => `'${m}'`).join(",")}}, but is '${opt.model}'`);
  }
  const model = opt.model;
  const covering = model === "max_cover" || model === "set_cover";
  opt.nFacilities = assertCount(opt.nFacilities, "nFacilities", model !== "set_cover");
  if (covering) {
    if (opt.cutoff === null) {
      throw new RangeError(`Assertion on cutoff failed: must not be null when model is ${model} (the minutes within which a demand point is covered).`);
    }
    assertNumber(opt.cutoff, "cutoff", { lower: 0, finite: true });
  } else if (opt.cutoff !== null) {
    throw new RangeError(`Assertion on cutoff failed: must be null when model is ${model} (the model has no service standard).`);
  }
  assertFlag(opt.swap, "swap");
  assertNumber(opt.minGain, "minGain", { lower: 0, finite: true });
  assertNumber(opt.coverage, "coverage", { lower: 0, upper: 1 });
  if (opt.coverage <= 0) fail("coverage", "Must be greater than 0");
  assertNumber(opt.unreachableTime, "unreachableTime", { lower: 0, finite: true, nullOk: true });
  if (opt.unreachableTime !== null && opt.unreachableTime <= 0) fail("unreachableTime", "Must be greater than 0");
  [opt.percentile] = assertIntegerish(opt.percentile, "percentile", { lower: 1, upper: 99, minLen: 1, maxLen: 1 });
  if (opt.maxTripDuration !== null) opt.maxTripDuration = assertCount(opt.maxTripDuration, "maxTripDuration", true);

  const d = locationPoints(demand, "demand", warn, routed);
  const c = locationPoints(candidates, "candidates", warn, routed);
  const e = opt.existing === null ? null : locationPoints(opt.existing, "existing", warn, routed);
  const w = locationWeights(d, opt.demandColname, "demand", "demandColname");
  const nExisting = e === null ? 0 : e.length;
  const room = locationCapacity(opt.capacity, e, c, model);
  if (e !== null) {
    const own = new Set(c.ids);
    const shared = e.ids.filter((id) => own.has(id));
    if (shared.length) {
      throw new RangeError(`\`candidates\` and \`existing\` must not share ids. Shared id${shared.length === 1 ? "" : "s"}: ${shared.slice(0, 10).map((i) => `"${i}"`).join(", ")}.`);
    }
  }
  if (c.length === 0) throw new RangeError("`candidates` must have at least one site.");
  // the sites of the table: the existing facilities, then the candidates
  const sites = { ids: e === null ? c.ids : [...e.ids, ...c.ids], length: nExisting + c.length };
  if (routed) {
    sites.lon = Float64Array.from([...(e === null ? [] : e.lon), ...c.lon]);
    sites.lat = Float64Array.from([...(e === null ? [] : e.lat), ...c.lat]);
  }
  const limit = opt.maxTripDuration !== null ? opt.maxTripDuration : covering ? Math.max(1, Math.ceil(opt.cutoff)) : 120;
  const [pi, pj, pt] = await locationPairs(network, d, sites, opt, limit, routed, fn);
  let res;
  try {
    res = rawLocateFacilities(
      d.length, sites.length, pi, pj, pt, w, nExisting, model, Math.round(opt.nFacilities),
      covering ? opt.cutoff : 0, opt.swap, opt.minGain, opt.coverage, room, opt.unreachableTime === null ? -1 : opt.unreachableTime,
    );
  } catch (err) {
    throw engineError(err);
  }
  const [chosenSites, marginal, cumulative, potential, assigned, minutes, , numbers, served, flowDemand, flowSite, flowServed] = res;
  const chosen = Array.from(chosenSites, (j) => j - nExisting);
  const isChosen = new Array(c.length).fill(false);
  for (const j of chosen) isChosen[j] = true;
  return {
    sites: {
      ...locationColumns(c, chosen),
      order: Int32Array.from(chosen, (_, k) => k + 1),
      marginal,
      cumulative,
    },
    candidates: {
      ...locationColumns(c),
      potential: potential.slice(nExisting),
      chosen: isChosen,
      ...(room.length ? { units: Int32Array.from(isChosen, (_, j) => chosen.filter((k) => k === j).length) } : {}),
    },
    demand: {
      ...locationColumns(d),
      demand: w,
      facility_id: Array.from(assigned, (j) => (j === NA_INT32 ? null : sites.ids[j])),
      travel_time: minutes,
      covered: Array.from(minutes, (t) => (covering ? t <= opt.cutoff : !Number.isNaN(t))),
      ...(room.length ? { served: Float64Array.from(served, (x, i) => (w[i] > 0 ? x / w[i] : 0)) } : {}),
    },
    summary: {
      model,
      n_sites: chosen.length,
      objective_before: numbers[0],
      objective_greedy: numbers[1],
      objective: numbers[2],
      covered_before: covering ? numbers[3] : null,
      covered: covering ? numbers[4] : null,
      upper_bound: model === "max_cover" ? numbers[8] : null,
      total_demand: numbers[5],
      unservable_demand: numbers[6],
      n_swaps: numbers[7],
    },
    ...(room.length
      ? {
        flows: {
          demand_id: Array.from(flowDemand, (i) => d.ids[i]),
          facility_id: Array.from(flowSite, (j) => sites.ids[j]),
          served: flowServed,
        },
      }
      : {}),
  };
}

/** Supply against demand around each place: the two-step floating catchment area. */
export async function floatingCatchment(network, demand, supply, options) {
  const fn = "floatingCatchment";
  const routed = locationSource(network, options, fn);
  const opt = withDefaults(
    options,
    {
      cutoff: null, decayFunction: "step", decayValue: null, demandColname: null, supplyColname: null,
      percentile: 50, maxTripDuration: null, travelTimes: null,
    },
    LOCATION_ROUTING,
  );
  const warn = warner(opt);
  const fun = opt.decayFunction;
  const value = assignDecay(fun, opt.decayValue);
  let cutoff = 0;
  if (fun === "fixed_exponential") {
    if (opt.cutoff !== null) throw new RangeError("Assertion on cutoff failed: must be null when decayFunction is fixed_exponential.");
  } else {
    if (opt.cutoff === null) throw new RangeError(`Assertion on cutoff failed: must not be null when decayFunction is ${fun}.`);
    assertNumber(opt.cutoff, "cutoff", { lower: 0, finite: true });
    if (opt.cutoff <= 0) fail("cutoff", "Must be greater than 0");
    cutoff = opt.cutoff;
  }
  [opt.percentile] = assertIntegerish(opt.percentile, "percentile", { lower: 1, upper: 99, minLen: 1, maxLen: 1 });
  if (opt.maxTripDuration !== null) opt.maxTripDuration = assertCount(opt.maxTripDuration, "maxTripDuration", true);
  const d = locationPoints(demand, "demand", warn, routed);
  const s = locationPoints(supply, "supply", warn, routed);
  const w = locationWeights(d, opt.demandColname, "demand", "demandColname");
  const cap = locationWeights(s, opt.supplyColname, "supply", "supplyColname");
  const limit = opt.maxTripDuration !== null ? opt.maxTripDuration : fun === "step" ? Math.max(1, Math.ceil(cutoff)) : 120;
  const [pi, pj, pt] = await locationPairs(network, d, s, opt, limit, routed, fn);
  let res;
  try {
    res = rawFloatingCatchment(d.length, s.length, pi, pj, pt, w, cap, cutoff, fun, value);
  } catch (err) {
    throw engineError(err);
  }
  const [index, ratio, catchmentDemand] = res;
  return {
    demand: { ...locationColumns(d), demand: w, accessibility: index },
    supply: { ...locationColumns(s), supply: cap, catchment_demand: catchmentDemand, ratio },
  };
}

function checkExpandedMode(modeList) {
  if (!modeList.transit) {
    unsupported(`An expanded or arrival travel time matrix by ${modeList.directModes} alone (use travelTimeMatrix() for street modes)`);
  }
}

const BREAKDOWN = ["access_time", "wait_time", "ride_time", "transfer_time", "egress_time"];

/** Column assembly of the expanded and arrival matrices. */
function expandedResult(res, o, d, breakdown, maxTripDuration) {
  const [from, to, departure, draw, access, wait, ride, transfer, egress, total, nRides, codes, levels] = res;
  const times = { access_time: access, wait_time: wait, ride_time: ride, transfer_time: transfer, egress_time: egress, total_time: total };
  const n = from.length;
  const routes = new Array(n);
  const hhmmss = new Map();
  const departureTime = new Array(n);
  for (let i = 0; i < n; i++) {
    // travel times beyond the trip limit become NA
    const over = total[i] > maxTripDuration;
    if (over) {
      for (const k in times) times[k][i] = NaN;
      nRides[i] = NA_INT32;
    }
    routes[i] = over || codes[i] < 0 ? null : levels[codes[i]];
    const s = departure[i];
    let t = hhmmss.get(s);
    if (t === undefined) {
      t = `${pad(Math.floor(s / 3600))}:${pad(Math.floor(s / 60) % 60)}:${pad(s % 60)}`;
      hhmmss.set(s, t);
    }
    departureTime[i] = t;
  }
  const out = { from_id: ids(from, o.ids), to_id: ids(to, d.ids), departure_time: departureTime, draw_number: draw };
  if (breakdown) for (const k of BREAKDOWN) out[k] = times[k];
  out.routes = routes;
  if (breakdown) out.n_rides = nRides;
  out.total_time = total;
  return out;
}

/** Minute-by-minute travel times. */
export async function expandedTravelTimeMatrix(network, origins, destinations, options) {
  const opt = withDefaults(options, { breakdown: false }, [...COMMON, "departureDatetime", "timeWindow"]);
  const warn = warner(opt);
  const o = pointsInput(origins, "origins", warn);
  const d = pointsInput(destinations, "destinations", warn);
  destinationIds(d);
  const modeList = assignMode(opt.mode, opt.modeEgress);
  checkExpandedMode(modeList);
  const departure = assignDeparture(opt.departureDatetime, modeList);
  assertNetwork(network);
  await checkTransitAvailabilityOnDate(network, departure, warn, opt.signal);
  const lim = streetLimits(opt, modeList);
  opt.timeWindow = assertCount(opt.timeWindow, "timeWindow", true);
  const seed = commonChecks(opt);
  checkOutputDir(opt.outputDir);
  assertFlag(opt.breakdown, "breakdown");
  const scenario = scenarioSpec(opt, network, warn);
  const parts = await network._route(
    "expanded", o,
    (olat, olon) => [
      olat, olon, d.lat, d.lon, modeList.transitMode, modeList.accessMode, modeList.egressMode,
      opt.bikeSpeed, Math.round(opt.maxLts), lim.bike, lim.car, false, departure.yyyymmdd, departure.seconds,
      Math.round(opt.timeWindow), lim.walk, lim.trip, opt.walkSpeed, Math.round(opt.maxRides),
      Math.round(opt.drawsPerMinute), seed, scenario,
    ],
    opt.nThreads, opt.signal,
  );
  const res = mergeExpanded(parts);
  return expandedResult(res, o, d, opt.breakdown, lim.trip);
}

/** Travel-time matrix for a time of arrival. */
export async function arrivalTravelTimeMatrix(network, origins, destinations, options) {
  const opt = withDefaults(options, { arrivalDatetime: null, breakdown: false }, COMMON);
  const warn = warner(opt);
  if (opt.arrivalDatetime === null || opt.arrivalDatetime === undefined) {
    throw new RangeError(
      "'arrivalDatetime' is required. Supply a datetime value specifying when trips must arrive. For trips that do not depend on time, use travelTimeMatrix().",
    );
  }
  checkThreads(opt.nThreads);
  assertNetwork(network);
  const o = pointsInput(origins, "origins", warn);
  const d = pointsInput(destinations, "destinations", warn);
  destinationIds(d);
  const modeList = assignMode(opt.mode, opt.modeEgress);
  checkExpandedMode(modeList);
  const lim = streetLimits(opt, modeList);
  // the departure is arrival - max_trip_duration
  const departure = assignDeparture(minusMinutes(opt.arrivalDatetime, lim.trip, "arrivalDatetime"), modeList, "arrivalDatetime");
  await checkTransitAvailabilityOnDate(network, departure, warn, opt.signal);
  const seed = commonChecks(opt);
  checkOutputDir(opt.outputDir);
  assertFlag(opt.breakdown, "breakdown");
  const scenario = scenarioSpec(opt, network, warn);
  // the engine's time window is max_trip_duration here
  const parts = await network._route(
    "expanded", o,
    (olat, olon) => [
      olat, olon, d.lat, d.lon, modeList.transitMode, modeList.accessMode, modeList.egressMode,
      opt.bikeSpeed, Math.round(opt.maxLts), lim.bike, lim.car, true, departure.yyyymmdd, departure.seconds, lim.trip,
      lim.walk, lim.trip, opt.walkSpeed, Math.round(opt.maxRides), Math.round(opt.drawsPerMinute), seed, scenario,
    ],
    opt.nThreads, opt.signal,
  );
  const res = mergeExpanded(parts);
  return expandedResult(res, o, d, opt.breakdown, lim.trip);
}

// ---------------------------------------------------------------------------
// Detailed itineraries

/** The pairs routed, as indices into the origins and destinations. */
function expandOdPairs(no, nd, allToAll, warn) {
  assertFlag(allToAll, "allToAll");
  const oi = [];
  const di = [];
  if (allToAll || no === 1 || nd === 1) {
    for (let i = 0; i < no; i++) for (let j = 0; j < nd; j++) { oi.push(i); di.push(j); }
    if (!allToAll && (no > 1 || nd > 1)) {
      warn(no === 1
        ? "'origins' was expanded to match the number of destinations."
        : "'destinations' was expanded to match the number of origins.");
    }
  } else if (no !== nd) {
    throw new RangeError(
      "When 'allToAll' is false, 'origins' and 'destinations' must either have the same number of rows or one of them must have only one row.",
    );
  } else {
    for (let i = 0; i < no; i++) { oi.push(i); di.push(i); }
  }
  return { oi, di };
}

function pick(p, idx) {
  const lat = new Float64Array(idx.length);
  const lon = new Float64Array(idx.length);
  const id = new Array(idx.length);
  idx.forEach((k, n) => { lat[n] = p.lat[k]; lon[n] = p.lon[k]; id[n] = p.ids[k]; });
  return { ids: id, lat, lon, length: idx.length };
}

/**
 * The optional properties of leg `k`, after `route`: with `rideDetails` the
 * trip, pattern, direction and stops of a ride (null on street legs), then
 * with `osmLinkIds` the ids of the streets; with `osmLinkIds` alone, its
 * four properties (the stop ids empty on street legs).
 */
function addLegIds(row, k, opt, osmIds, edgeIds, boardStop, alightStop, ride) {
  if (opt.rideDetails) {
    const [tripId, pattern, direction, boardSequence, alightSequence] = ride;
    const isRide = pattern[k] >= 0;
    row.trip_id = tripId[k] === "" ? null : tripId[k];
    row.pattern = isRide ? pattern[k] : null;
    row.direction_id = direction[k] >= 0 ? direction[k] : null;
    row.board_stop_id = isRide ? boardStop[k] : null;
    row.alight_stop_id = isRide ? alightStop[k] : null;
    row.board_stop_sequence = isRide ? boardSequence[k] : null;
    row.alight_stop_sequence = isRide ? alightSequence[k] : null;
    if (opt.osmLinkIds) {
      row.osm_id_list = osmIds[k];
      row.edge_id_list = edgeIds[k];
    }
  } else if (opt.osmLinkIds) {
    row.osm_id_list = osmIds[k];
    row.edge_id_list = edgeIds[k];
    row.board_stop_id = boardStop[k];
    row.alight_stop_id = alightStop[k];
  }
}

/**
 * Detailed itineraries between origin-destination pairs. Rows (one per leg) as objects, or
 * GeoJSON features with `dropGeometry: false` (the default).
 */
export async function detailedItineraries(network, origins, destinations, options) {
  const opt = withDefaults(
    options,
    { suboptimalMinutes: 0, shortestPath: true, allToAll: false, fareStructure: null, maxFare: Infinity, dropGeometry: false, osmLinkIds: false, rideDetails: false, avoid: null },
    // no drawsPerMinute or seed here
    [...COMMON.filter((k) => k !== "drawsPerMinute" && k !== "seed"), "departureDatetime", "timeWindow"],
  );
  const warn = warner(opt);
  assertNetwork(network);
  const all = opt.allToAll === true;
  let o = pointsInput(origins, "origins", warn, all);
  let d = pointsInput(destinations, "destinations", warn, all);
  const { oi, di } = expandOdPairs(o.length, d.length, opt.allToAll, warn);
  o = pick(o, oi);
  d = pick(d, di);
  const modeList = assignMode(opt.mode, opt.modeEgress);
  const departure = assignDeparture(opt.departureDatetime, modeList);
  // public transport on a network with frequency-based trips is routed
  // with expected waits (see "Frequency-based trips" in the guide)
  let expectedWaits = false;
  if (modeList.transit) {
    await checkTransitAvailabilityOnDate(network, departure, warn, opt.signal);
    expectedWaits = network.info().frequencies === true;
  }
  const lim = streetLimits(opt, modeList);
  assertFlag(opt.shortestPath, "shortestPath");
  assertFlag(opt.dropGeometry, "dropGeometry");
  assertFlag(opt.osmLinkIds, "osmLinkIds");
  assertFlag(opt.rideDetails, "rideDetails");
  assertFlag(opt.verbose, "verbose");
  assertFlag(opt.progress, "progress");
  if (opt.dropGeometry && opt.osmLinkIds) {
    throw new RangeError("To set osmLinkIds to `true`, the parameter 'dropGeometry' must also be `false`");
  }
  opt.timeWindow = assertCount(opt.timeWindow, "timeWindow", true);
  checkSpeed(opt.walkSpeed, "walk");
  checkSpeed(opt.bikeSpeed, "bike");
  opt.maxRides = assertCount(opt.maxRides, "maxRides", true);
  checkMaxLts(opt.maxLts);
  checkMcDraws(1, opt.timeWindow, modeList.transit && !expectedWaits && !(opt.shortestPath && (opt.fareStructure === null || opt.fareStructure === undefined)));
  checkThreads(opt.nThreads);
  const fares = await fareArg(opt.fareStructure, opt.maxFare, network, opt.signal);
  checkOutputDir(opt.outputDir);
  opt.suboptimalMinutes = assertCount(opt.suboptimalMinutes, "suboptimalMinutes");
  if (fares !== null && opt.suboptimalMinutes > 0) {
    throw new RangeError("Assertion on 'suboptimalMinutes' failed: Must be 0 when calculating fares with detailedItineraries().");
  }
  if (opt.shortestPath && opt.suboptimalMinutes > 0) {
    throw new RangeError("Assertion on 'suboptimalMinutes' failed: Must be 0 when 'shortestPath' is true.");
  }
  if (expectedWaits && opt.suboptimalMinutes > 0) {
    throw new RangeError(
      "Assertion on 'suboptimalMinutes' failed: Must be 0 on a network with frequency-based trips, whose alternatives are the fastest trip of each departure minute (none slower is kept).",
    );
  }
  const avoid = avoidArg(opt.avoid, network, modeList);
  const scenario = scenarioSpec(opt, network, warn);
  let start = 0;
  const parts = await network._route(
    "itineraries", o,
    (olat, olon) => {
      const s = start;
      start += olat.length;
      return [
        olat, olon, d.lat.slice(s, s + olat.length), d.lon.slice(s, s + olat.length),
        modeList.directModes, modeList.transitMode, modeList.egressMode, departure.yyyymmdd, departure.seconds,
        Math.round(opt.timeWindow), lim.walk, lim.bike, lim.car, lim.trip, opt.walkSpeed, opt.bikeSpeed,
        Math.round(opt.maxRides), Math.round(opt.maxLts), opt.shortestPath, scenario, opt.osmLinkIds,
        Math.round(opt.suboptimalMinutes), fares, opt.maxFare, opt.rideDetails, avoid,
      ];
    },
    opt.nThreads, opt.signal,
  );
  const rows = [];
  const dependent = [];
  for (const { offset, result } of parts) {
    for (const i of result[20]) dependent.push(i + offset);
  }
  for (const w of rawItineraryWarnings(Int32Array.from(dependent), o.length)) warn(w);
  // the waits are expected ones: said once per call
  if (parts.some(({ result }) => result[22] !== null && result[22] !== undefined)) warn(rawExpectedWaitNote());
  for (const { offset, result } of parts) {
    const [pair, option, totalDistance, segment, distance, nPoints, totalDuration, segmentDuration, wait, x, y, dep, mode, route,
      osmIds, edgeIds, boardStop, alightStop, totalFare, cumulativeFare, , ride, expectedWait, ...road] = result;
    let at = 0;
    for (let k = 0; k < pair.length; k++) {
      const i = pair[k] + offset;
      const row = {
        from_id: o.ids[i], from_lat: o.lat[i], from_lon: o.lon[i],
        to_id: d.ids[i], to_lat: d.lat[i], to_lon: d.lon[i],
        option: option[k], departure_time: dep[k], total_duration: totalDuration[k],
        total_distance: totalDistance[k],
        ...(fares !== null ? { total_fare: totalFare[k] } : {}),
        segment: segment[k], mode: mode[k],
        ...(fares !== null ? { cumulative_fare: cumulativeFare[k] } : {}),
        segment_duration: segmentDuration[k], wait: wait[k],
        ...(expectedWait ? { expected_wait: expectedWait[k] === 1 } : {}),
        distance: distance[k], route: route[k], ...roadProperties(road, k),
      };
      addLegIds(row, k, opt, osmIds, edgeIds, boardStop, alightStop, ride);
      const n = nPoints[k];
      if (opt.dropGeometry) {
        rows.push(row);
      } else {
        const coordinates = [];
        for (let p = at; p < at + n; p++) coordinates.push([x[p], y[p]]);
        rows.push({ type: "Feature", properties: row, geometry: { type: "LineString", coordinates } });
      }
      at += n;
    }
  }
  return opt.dropGeometry ? rows : { type: "FeatureCollection", features: rows };
}

// ---------------------------------------------------------------------------
// Driving directions

const OSRM_CHOICES = {
  format: ["table", "osrm"],
  geometry: ["polyline6", "polyline", "geojson"],
  drivingSide: ["right", "left"],
};

/** Stop unless the option `name` is one of these texts. */
function assertOneOf(x, name, choices) {
  if (typeof x !== "string") fail(name, "Must be of type 'string'", TypeError);
  if (choices.includes(x)) return;
  const last = choices.length - 1;
  const listed = choices.slice(0, last).map((c) => `"${c}"`).join(", ");
  throw new RangeError(`'${name}' must be ${listed} or "${choices[last]}", not "${x}".`);
}

/**
 * What the trips keep off, without repeats; `modeList` is that of the trips
 * that may be by something else than a car.
 */
function avoidArg(avoid, network, modeList = null) {
  if (avoid === null || (Array.isArray(avoid) && avoid.length === 0)) return [];
  const names = asStrings(avoid, "avoid");
  for (const name of names) assertOneOf(name, "avoid", ["toll", "ferry", "unpaved"]);
  if (modeList !== null && (modeList.transit || modeList.directModes !== "CAR")) {
    throw new RangeError("'avoid' is for car trips without public transport: it goes with mode \"CAR\" alone.");
  }
  if (!network.info().road_features) {
    throw new RangeError(
      "'avoid' needs the tolls, ferries and unpaved streets, and the network was built without them. Build it with buildNetwork({ ..., roadFeatures: true }).",
    );
  }
  return uniq(names);
}

/**
 * The properties of row `k` from the columns of the road features: none on a
 * network without them, whose results have no such columns.
 */
function roadProperties(columns, k) {
  if (columns.length === 0) return {};
  const [toll, ferry, unpaved, notAvoided] = columns;
  const metres = (column) => (column[k] >= 0 ? column[k] : null);
  return { toll_distance: metres(toll), ferry_distance: metres(ferry), unpaved_distance: metres(unpaved), not_avoided: notAvoided[k] };
}

/**
 * The options of the two formats of drivingDirections() and matchTrace(),
 * checked: null for the table, `[geometry, drivingSide]` for the answers of OSRM.
 */
function osrmArg(opt) {
  for (const [name, choices] of Object.entries(OSRM_CHOICES)) {
    if (opt[name] !== null || name === "format") assertOneOf(opt[name], name, choices);
  }
  if (opt.format === "table") {
    for (const name of ["geometry", "drivingSide"]) {
      if (opt[name] !== null) {
        throw new RangeError(`'${name}' is an option of format "osrm": leave it out with format "table".`);
      }
    }
    return null;
  }
  if (opt.dropGeometry) throw new RangeError("Format \"osrm\" needs the lines: 'dropGeometry' must be false.");
  return [opt.geometry ?? "polyline6", opt.drivingSide ?? "right"];
}

/**
 * The maneuvers of the fastest car trip of each pair, as GeoJSON features
 * or, with `dropGeometry: true`, rows; with `format: "osrm"`, an object per
 * pair with a route answer of OSRM. See index.d.ts.
 */
export async function drivingDirections(network, origins, destinations, options) {
  const opt = withDefaults(
    options,
    { allToAll: false, dropGeometry: false, format: "table", geometry: null, drivingSide: null, avoid: null },
    ["departureDatetime", "maxCarTime", "maxTripDuration", "walkSpeed", "newCarspeeds", "carspeedScale", "nThreads", "verbose", "progress"],
  );
  const warn = warner(opt);
  assertNetwork(network);
  const all = opt.allToAll === true;
  let o = pointsInput(origins, "origins", warn, all);
  let d = pointsInput(destinations, "destinations", warn, all);
  const { oi, di } = expandOdPairs(o.length, d.length, opt.allToAll, warn);
  o = pick(o, oi);
  d = pick(d, di);
  const departure = assignDeparture(opt.departureDatetime, assignMode("CAR", "WALK"));
  const car = maxStreetTime(opt.maxCarTime, null, opt.maxTripDuration, "car");
  const trip = Math.min(car, Math.round(opt.maxTripDuration));
  checkSpeed(opt.walkSpeed, "walk");
  assertFlag(opt.dropGeometry, "dropGeometry");
  const osrm = osrmArg(opt);
  checkThreads(opt.nThreads);
  assertFlag(opt.verbose, "verbose");
  assertFlag(opt.progress, "progress");
  if (!network.info().street_names) {
    throw new RangeError(
      "drivingDirections() needs the names of the streets, and the network was built without them. Build it with buildNetwork({ ..., streetNames: true }).",
    );
  }
  const avoid = avoidArg(opt.avoid, network);
  const scenario = scenarioSpec(opt, network, warn);
  let start = 0;
  const parts = await network._route(
    "driving_directions", o,
    (olat, olon) => {
      const s = start;
      start += olat.length;
      return [
        olat, olon, d.lat.slice(s, s + olat.length), d.lon.slice(s, s + olat.length), departure.seconds, car, trip,
        opt.walkSpeed, opt.dropGeometry, scenario, osrm === null ? undefined : osrm[0], osrm === null ? "" : osrm[1], avoid,
      ];
    },
    opt.nThreads, opt.signal,
  );
  if (osrm !== null) {
    const rows = [];
    for (const { offset, result } of parts) {
      result.forEach((text, k) => rows.push({ from_id: o.ids[k + offset], to_id: d.ids[k + offset], osrm: JSON.parse(text) }));
    }
    return rows;
  }
  const rows = parts.flatMap(({ offset, result: [pair, ...columns] }) => {
    return maneuverRows(columns, opt.dropGeometry, (k) => ({ from_id: o.ids[pair[k] + offset], to_id: d.ids[pair[k] + offset] }));
  });
  return opt.dropGeometry ? rows : { type: "FeatureCollection", features: rows };
}

/**
 * The maneuvers of these columns, from `step` on, as rows that begin with
 * the properties `ids(k)`, or as features.
 */
function maneuverRows(columns, dropGeometry, ids) {
  const [step, exit, distance, duration, before, after, nPoints, lon, lat, x, y,
    type, modifier, name, ref, destination, destinationRef, junctionRef, ...road] = columns;
  const rows = Array.from(step, (s, k) => ({
    ...ids(k), step: s, type: type[k], modifier: modifier[k],
    exit: exit[k] > 0 ? exit[k] : null, name: name[k], ref: ref[k], destination: destination[k],
    destination_ref: destinationRef[k], junction_ref: junctionRef[k], distance: distance[k], duration: duration[k],
    bearing_before: before[k] >= 0 ? before[k] : null, bearing_after: after[k] >= 0 ? after[k] : null,
    lon: lon[k], lat: lat[k], ...roadProperties(road, k),
  }));
  return dropGeometry ? rows : lineFeatures(rows, x, y, nPoints);
}

/** The rows as features, each with the next `nPoints[k]` points as its line. */
function lineFeatures(rows, x, y, nPoints) {
  let at = 0;
  return rows.map((properties, k) => {
    const coordinates = [];
    for (const end = at + nPoints[k]; at < end; at++) coordinates.push([x[at], y[at]]);
    return { type: "Feature", properties, geometry: { type: "LineString", coordinates } };
  });
}

// ---------------------------------------------------------------------------
// Map matching

/**
 * An id as text; null for a missing or a blank one, and for what is no id. A number of 2^53 or more may not be the
 * one that was written, and two ids may be one: an error.
 */
function idText(x) {
  if (typeof x === "string") return x.trim() === "" ? null : x;
  if (typeof x === "bigint") return String(x);
  if (typeof x !== "number" || Number.isNaN(x)) return null;
  if (Math.abs(x) >= 2 ** 53) {
    throw new RangeError(`An id of 'trace' is the number ${Number.isFinite(x) ? BigInt(x) : x}, too large to be exact (2^53 or more): give it as text.`);
  }
  return String(x);
}

/** The traces of the bytes, or the text, of a .gpx, .kml, .geojson or .json file. */
function traceFile(name, data, nameOf, dataOf, warn) {
  assertString(name, nameOf);
  const bytes = typeof data === "string" ? new TextEncoder().encode(data) : bytesOf(data, dataOf);
  if (/\.csv$/i.test(name)) {
    throw new RangeError(`Only .gpx, .kml, .geojson and .json files are read, not "${name}": give matchTrace() its points as rows {trace_id, lon, lat}.`);
  }
  let parts;
  try {
    parts = rawReadTraces(name, bytes);
  } catch (e) {
    throw engineError(e);
  }
  const [ids, nPoints, lat, lon, note] = parts;
  if (note !== null) warn(note);
  return { ids, nPoints, lat, lon };
}

/** The points of a table, by `trace_id` in the order these first appear. */
function tracePoints(trace) {
  const isRows = Array.isArray(trace);
  const n = (isRows ? trace : trace.lon ?? []).length;
  const [lon, lat] = ["lon", "lat"].map((c) => {
    const col = column(trace, c);
    if (col === null || col === undefined || typeof col !== "object" || typeof col.length !== "number") fail(`trace.${c}`, "Must be of type 'numeric'", TypeError);
    if (col.length !== n) fail("trace", "Columns 'lon' and 'lat' must have the same length");
    return Array.from(col, (v, i) => {
      if (v === null || v === undefined || Number.isNaN(v)) throw new RangeError(`A coordinate is missing in row ${i + 1} of 'trace': leave the point out.`);
      if (typeof v !== "number") fail(`trace.${c}`, "Must be of type 'numeric'", TypeError);
      return v;
    });
  });
  if (n === 0) throw new RangeError("'trace' has no points.");
  const col = isRows && trace.every((r) => r.trace_id === undefined) ? undefined : column(trace, "trace_id");
  const groups = new Map();
  if (col === undefined || col === null) {
    groups.set("1", Array.from(lon, (_, i) => i));
  } else {
    if (col.length !== n) fail("trace", "Columns 'lon' and 'trace_id' must have the same length");
    for (let i = 0; i < n; i++) {
      const id = idText(col[i]);
      if (id === null) throw new RangeError(`The trace_id is missing in row ${i + 1} of 'trace'.`);
      if (groups.has(id)) groups.get(id).push(i);
      else groups.set(id, [i]);
    }
  }
  const rows = [...groups.values()].flat();
  return {
    ids: [...groups.keys()],
    nPoints: Array.from(groups.values(), (g) => g.length),
    lat: Float64Array.from(rows, (i) => lat[i]),
    lon: Float64Array.from(rows, (i) => lon[i]),
  };
}

/** The lines of a GeoJSON object, each a trace; other geometries are left out. */
function traceLines(json, warn) {
  let others = 0;
  const line = (coordinates) => {
    const isPosition = (p) => Array.isArray(p) && typeof p[0] === "number" && typeof p[1] === "number";
    if (!Array.isArray(coordinates) || !coordinates.every(isPosition)) throw new RangeError("'trace' has bad coordinates in a geometry.");
    return coordinates;
  };
  const linesOf = (g) => {
    const type = g === null || g === undefined ? undefined : g.type;
    if (type === "LineString") return [line(g.coordinates)];
    if (type === "MultiLineString") {
      if (!Array.isArray(g.coordinates)) line(g.coordinates);
      return g.coordinates.map(line);
    }
    if (type === "GeometryCollection") return (Array.isArray(g.geometries) ? g.geometries : []).flatMap(linesOf);
    if (type !== undefined && !["Point", "MultiPoint", "Polygon", "MultiPolygon"].includes(type)) {
      throw new RangeError(`'trace' is not GeoJSON: "${type}" is no type of geometry.`);
    }
    others += 1;
    return [];
  };
  const names = [];
  const nLines = [];
  const lines = [];
  // a geometry or a feature that has such a member too is itself
  const isCollection = json.type === "FeatureCollection" && Array.isArray(json.features);
  for (const f of isCollection ? json.features : [json]) {
    const isFeature = f !== null && typeof f === "object" && f.type === "Feature";
    const all = linesOf(isFeature ? f.geometry : f);
    if (all.length === 0) continue;
    // a line with no points is no trace
    const kept = all.filter((l) => l.length > 0);
    const p = (isFeature && f.properties) || {};
    const first = [p.trace_id, p.id, isFeature ? f.id : null, p.name].find((v) => idText(v) !== null);
    names.push(idText(first) ?? "");
    nLines.push(kept.length);
    for (const l of kept) lines.push(l);
  }
  if (lines.length === 0) {
    throw new RangeError(`'trace' has no lines (LineString, MultiLineString)${others ? ": give points as rows {lon, lat}" : ""}.`);
  }
  if (others) warn(`${others} geometry(ies) of 'trace' other than lines are left out.`);
  const points = lines.flat();
  return {
    ids: rawTraceIds(names, Int32Array.from(nLines)),
    nPoints: lines.map((l) => l.length),
    lat: Float64Array.from(points, (p) => p[1]),
    lon: Float64Array.from(points, (p) => p[0]),
  };
}

/** The traces of matchTrace(): their ids, how many points each has, and the points of all of them. */
function traceInput(trace, warn) {
  if (trace !== null && typeof trace === "object") {
    if (Array.isArray(trace)) {
      if (trace.every((r) => r !== null && typeof r === "object")) return tracePoints(trace);
    } else if (typeof trace.type === "string") return traceLines(trace, warn);
    else if (trace.data !== undefined) return traceFile(trace.name, trace.data, "trace.name", "trace.data", warn);
    else if (trace.lon !== undefined || trace.lat !== undefined) return tracePoints(trace);
  }
  fail("trace", "Must be points (an array of {lon, lat} objects or an object of columns {lon, lat}, with trace_id for more than one trace), a GeoJSON object of lines, or a .gpx, .kml or .geojson file {name, data}", TypeError);
}

/**
 * The points of the traces of a .gpx, .kml, .geojson or .json file, one row
 * per point. See index.d.ts.
 */
export function readTrace(name, data) {
  needInit();
  const { ids, nPoints, lat, lon } = traceFile(name, data, "name", "data", warner());
  let at = 0;
  return ids.flatMap((id, t) => Array.from({ length: nPoints[t] }, (_, k) => {
    const row = { trace_id: id, point: k + 1, lon: lon[at], lat: lat[at] };
    at += 1;
    return row;
  }));
}

/**
 * The streets that lines and GPS traces follow by car: the route, the place
 * of each point or the directions. See index.d.ts.
 */
export async function matchTrace(network, trace, options) {
  const opt = withDefaults(
    options,
    { mode: "CAR", radius: 50, gpsAccuracy: 10, output: "route", dropGeometry: false, format: "table", geometry: null, drivingSide: null },
    ["newCarspeeds", "carspeedScale", "nThreads", "verbose", "progress"],
  );
  const warn = warner(opt);
  assertNetwork(network);
  assertString(opt.mode, "mode");
  if (opt.mode.toUpperCase() !== "CAR") {
    unsupported(`mode "${opt.mode}" in matchTrace()`, ': traces are matched to the streets of cars ("CAR")');
  }
  assertNumber(opt.radius, "radius", { lower: 0, upper: 1000 });
  if (opt.radius === 0) fail("radius", "Element 1 is not > 0");
  assertNumber(opt.gpsAccuracy, "gpsAccuracy", { lower: 0.01, upper: 1000 });
  assertOneOf(opt.output, "output", ["route", "points", "directions"]);
  assertFlag(opt.dropGeometry, "dropGeometry");
  const osrm = osrmArg(opt);
  if (osrm !== null && opt.output !== "directions") {
    throw new RangeError(`Format "osrm" gives the directions: it goes with output "directions", not "${opt.output}".`);
  }
  checkThreads(opt.nThreads);
  assertFlag(opt.verbose, "verbose");
  assertFlag(opt.progress, "progress");
  if (opt.output === "directions" && !network.info().street_names) {
    throw new RangeError(
      "matchTrace() with output \"directions\" needs the names of the streets, and the network was built without them. Build it with buildNetwork({ ..., streetNames: true }).",
    );
  }
  const scenario = scenarioSpec(opt, network, warn);
  const t = traceInput(trace, warn);
  const n = t.ids.length;
  // the traces are divided among the workers, not their points
  let first = 0;
  let from = 0;
  const parts = await network._route(
    "match_trace", { length: n, lat: new Float64Array(n), lon: new Float64Array(n) },
    (share) => {
      const nPoints = Int32Array.from(t.nPoints.slice(first, first + share.length));
      const ids = t.ids.slice(first, first + share.length);
      const to = from + nPoints.reduce((a, b) => a + b, 0);
      const [lat, lon] = [t.lat.slice(from, to), t.lon.slice(from, to)];
      first += share.length;
      from = to;
      return [
        ids, nPoints, lat, lon, opt.radius, opt.gpsAccuracy, opt.output, opt.dropGeometry, scenario,
        osrm === null ? undefined : osrm[0], osrm === null ? "" : osrm[1],
      ];
    },
    opt.nThreads, opt.signal,
  );
  const lost = parts.flatMap(({ result }) => result[0]);
  if (lost.length) warn(`${lost.length} trace(s) follow no street that a car may use: ${lost.map((i) => `"${i}"`).join(", ")}.`);
  if (osrm !== null) {
    return parts.flatMap(({ offset, result }) => result[1].map((text, k) => ({ trace_id: t.ids[k + offset], osrm: JSON.parse(text) })));
  }
  const rows = parts.flatMap(({ offset, result: [, ...columns] }) => matchRows(columns, opt, (k) => t.ids[k + offset]));
  return opt.dropGeometry || opt.output === "points" ? rows : { type: "FeatureCollection", features: rows };
}

/** The rows, or the features, of a table of matchTrace(); `idOf(k)` is the id of trace `k`. */
function matchRows([trace, ...columns], opt, idOf) {
  if (opt.output === "directions") {
    const [stretch, ...rest] = columns;
    return maneuverRows(rest, opt.dropGeometry, (k) => ({ trace_id: idOf(trace[k]), stretch: stretch[k] }));
  }
  if (opt.output === "route") {
    const [stretch, matched, firstPoint, lastPoint, distance, duration, edgeIds, x, y, nPoints] = columns;
    const rows = Array.from(trace, (t, k) => ({
      trace_id: idOf(t), stretch: stretch[k], matched: matched[k] === 1, first_point: firstPoint[k], last_point: lastPoint[k],
      distance: distance[k], duration: duration[k] >= 0 ? duration[k] : null, edge_ids: edgeIds[k],
    }));
    return opt.dropGeometry ? rows : lineFeatures(rows, x, y, nPoints);
  }
  const [point, lon, lat, matched, stretch, edgeId, osmId, offset, distance, matchedLon, matchedLat] = columns;
  return Array.from(trace, (t, k) => {
    const on = matched[k] === 1;
    return {
      trace_id: idOf(t), point: point[k], lon: lon[k], lat: lat[k], matched: on, stretch: stretch[k],
      edge_id: on ? edgeId[k] : null, osm_id: on ? osmId[k] : null, offset: on ? offset[k] : null,
      distance: on ? distance[k] : null, matched_lon: on ? matchedLon[k] : null, matched_lat: on ? matchedLat[k] : null,
    };
  });
}

// ---------------------------------------------------------------------------
// Trip options

const TRIP_CRITERIA = ["TIME", "FARE", "TRANSFERS", "WALK"];

/** The criteria of tripOptions(): the default, or a subset of the four names. */
function tripCriteria(criteria, fareStructure) {
  const fares = fareStructure !== null && fareStructure !== undefined;
  if (criteria === null || criteria === undefined) {
    return TRIP_CRITERIA.filter((c) => c !== "FARE" || fares);
  }
  const list = typeof criteria === "string" ? [criteria] : criteria;
  if (!Array.isArray(list) || list.length === 0 || !list.every((c) => typeof c === "string")) {
    fail("criteria", "Must be a non-empty array of strings", TypeError);
  }
  const out = list.map((c) => c.toUpperCase());
  if (new Set(out).size !== out.length) fail("criteria", "Contains duplicated values");
  const bad = out.filter((c) => !TRIP_CRITERIA.includes(c));
  if (bad.length) {
    fail("criteria", `Must be a subset of {'TIME','FARE','TRANSFERS','WALK'}, but has additional elements {${bad.map((b) => `'${b}'`).join(",")}}`);
  }
  if (out.includes("FARE") && !fares) {
    throw new RangeError('The "FARE" criterion needs a fareStructure: create one with setupFareStructure() or readFareStructure().');
  }
  return out;
}

/**
 * peabiru's own multi-criteria trip planner: for each origin-destination
 * pair, the trips not dominated on the chosen criteria at each departure
 * minute, merged into options. Returns `{ options, itineraries, departures }`
 * (see index.d.ts).
 */
export async function tripOptions(network, origins, destinations, options) {
  const opt = withDefaults(
    options,
    {
      mode: ["WALK", "TRANSIT"], criteria: null, maxOptions: Infinity, walkResolution: 60, allToAll: false,
      itineraries: true, byDeparture: false, fareStructure: null, maxFare: Infinity,
      dropGeometry: false, osmLinkIds: false, rideDetails: false,
    },
    [
      "modeEgress", "maxWalkTime", "maxBikeTime", "maxCarTime", "maxTripDuration", "walkSpeed",
      "bikeSpeed", "maxRides", "maxLts", "newCarspeeds", "carspeedScale", "newLts", "nThreads",
      "verbose", "progress", "outputDir", "departureDatetime", "timeWindow",
    ],
  );
  const warn = warner(opt);
  assertNetwork(network);
  const all = opt.allToAll === true;
  let o = pointsInput(origins, "origins", warn, all);
  let d = pointsInput(destinations, "destinations", warn, all);
  const { oi, di } = expandOdPairs(o.length, d.length, opt.allToAll, warn);
  o = pick(o, oi);
  d = pick(d, di);
  const modeList = assignMode(opt.mode, opt.modeEgress);
  const departure = assignDeparture(opt.departureDatetime, modeList);
  if (modeList.transit) await checkTransitAvailabilityOnDate(network, departure, warn, opt.signal);
  const criteria = tripCriteria(opt.criteria, opt.fareStructure);
  const lim = streetLimits(opt, modeList);
  opt.timeWindow = assertCount(opt.timeWindow, "timeWindow", true);
  checkSpeed(opt.walkSpeed, "walk");
  checkSpeed(opt.bikeSpeed, "bike");
  opt.maxRides = assertCount(opt.maxRides, "maxRides", true);
  checkMaxLts(opt.maxLts);
  opt.maxOptions = whole(opt.maxOptions);
  assertNumber(opt.maxOptions, "maxOptions", { lower: 1 });
  if (Number.isFinite(opt.maxOptions)) opt.maxOptions = assertCount(opt.maxOptions, "maxOptions", true);
  opt.walkResolution = assertCount(opt.walkResolution, "walkResolution", true);
  for (const name of ["itineraries", "byDeparture", "dropGeometry", "osmLinkIds", "rideDetails", "verbose", "progress"]) assertFlag(opt[name], name);
  if (opt.dropGeometry && opt.osmLinkIds) {
    throw new RangeError("To set osmLinkIds to `true`, the parameter 'dropGeometry' must also be `false`");
  }
  checkThreads(opt.nThreads);
  const fares = await fareArg(opt.fareStructure, opt.maxFare, network, opt.signal);
  checkOutputDir(opt.outputDir);
  const scenario = scenarioSpec(opt, network, warn);
  let start = 0;
  const parts = await network._route(
    "trip_options", o,
    (olat, olon) => {
      const s = start;
      start += olat.length;
      return [
        olat, olon, d.lat.slice(s, s + olat.length), d.lon.slice(s, s + olat.length),
        modeList.directModes, modeList.transitMode, modeList.egressMode, departure.yyyymmdd, departure.seconds,
        Math.round(opt.timeWindow), criteria, lim.walk, lim.bike, lim.car, lim.trip, opt.walkSpeed, opt.bikeSpeed,
        Math.round(opt.maxRides), Math.round(opt.maxLts), scenario, fares, opt.maxFare,
        Number.isFinite(opt.maxOptions) ? Math.round(opt.maxOptions) : 0, opt.itineraries, opt.osmLinkIds,
        Math.round(opt.walkResolution), opt.rideDetails,
      ];
    },
    opt.nThreads, opt.signal,
  );
  const rows = [];
  const deps = [];
  const legs = [];
  const key = (i) => ({ from_id: o.ids[i], to_id: d.ids[i] });
  for (const { offset, result } of parts) {
    const [[pair, option, transfers, nDep, total, fare, walk, dep, arr, first, last, desc],
      [dPair, dOption, dTotal, dDep, dArr],
      [lPair, lOption, segment, distance, nPoints, cum, segDur, wait, x, y, mode, route,
        osmIds, edgeIds, boardStop, alightStop, ride]] = result;
    for (let k = 0; k < pair.length; k++) {
      rows.push({
        ...key(pair[k] + offset), option: option[k], total_time: total[k],
        ...(fares !== null ? { fare: fare[k] } : {}),
        transfers: transfers[k], walk_time: walk[k], departure_time: dep[k], arrival_time: arr[k],
        n_departures: nDep[k], first_departure: first[k], last_departure: last[k], description: desc[k],
      });
    }
    if (opt.byDeparture) {
      for (let k = 0; k < dPair.length; k++) {
        deps.push({
          ...key(dPair[k] + offset), option: dOption[k], departure_time: dDep[k],
          arrival_time: dArr[k], total_time: dTotal[k],
        });
      }
    }
    let at = 0;
    for (let k = 0; k < lPair.length; k++) {
      const row = {
        ...key(lPair[k] + offset), option: lOption[k], segment: segment[k], mode: mode[k],
        ...(fares !== null ? { cumulative_fare: cum[k] } : {}),
        segment_duration: segDur[k], wait: wait[k], distance: distance[k], route: route[k],
      };
      addLegIds(row, k, opt, osmIds, edgeIds, boardStop, alightStop, ride);
      const n = nPoints[k];
      if (opt.dropGeometry) {
        legs.push(row);
      } else {
        const coordinates = [];
        for (let p = at; p < at + n; p++) coordinates.push([x[p], y[p]]);
        legs.push({ type: "Feature", properties: row, geometry: { type: "LineString", coordinates } });
      }
      at += n;
    }
  }
  let itineraries = null;
  if (opt.itineraries) itineraries = opt.dropGeometry ? legs : { type: "FeatureCollection", features: legs };
  return { options: rows, itineraries, departures: opt.byDeparture ? deps : null };
}

// ---------------------------------------------------------------------------
// Isochrones

const STREET_CLASSES = ["MOTORWAY", "PRIMARY", "SECONDARY", "TERTIARY", "OTHER"];

const ISOCHRONE = [
  "maxWalkTime", "maxBikeTime", "maxCarTime", "maxTripDuration", "walkSpeed", "bikeSpeed", "maxRides", "maxLts",
  "drawsPerMinute", "seed", "nThreads", "verbose", "progress", "departureDatetime", "timeWindow",
];

/** The checks of the cutoffs: the cutoffs with 0, sorted and distinct, and the trip limit. */
function isochroneCutoffs(cutoffs) {
  cm.assert(cm.checkNumeric(cutoffs, { lower: 0, finite: true, anyMissing: false, minLen: 1 }), "cutoffs");
  // one as good as a whole number is that number; others stay as they are
  const values = new Vec(cutoffs).values.map(whole);
  // the whole minutes of the largest cutoff are the trip limit (NA out of
  // the integer range, which the trip limit's check then refuses)
  const top = Math.max(...values);
  const limit = top <= INT_MAX ? Math.trunc(top) : NaN;
  const cuts = [...new Set([0, ...values])].sort((a, b) => a - b);
  if (cuts.length < 2) throw new RangeError("'cutoffs' must contain at least one value greater than 0.");
  return { cuts, limit };
}

/** The MultiPolygon coordinates of each row, from the flat columns. */
function multipolygons(nPolygons, nRings, nPoints, x, y) {
  const out = new Array(nPolygons.length);
  let ring = 0;
  let poly = 0;
  let point = 0;
  for (let r = 0; r < nPolygons.length; r++) {
    const polys = [];
    for (let p = 0; p < nPolygons[r]; p++, poly++) {
      const rings = [];
      for (let k = 0; k < nRings[poly]; k++, ring++) {
        const coords = new Array(nPoints[ring]);
        for (let i = 0; i < nPoints[ring]; i++, point++) coords[i] = [x[point], y[point]];
        rings.push(coords);
      }
      polys.push(rings);
    }
    out[r] = polys;
  }
  return out;
}

/**
 * Isochrones: the areas (`polygonOutput: true`) or
 * the street segments (`polygonOutput: false`) reached from each origin
 * within each cutoff, as a GeoJSON FeatureCollection.
 */
export async function isochrone(network, origins, options) {
  const opt = withDefaults(
    options,
    { mode: "transit", modeEgress: "walk", cutoffs: [0, 15, 30], zoom: 10, polygonOutput: true, percentiles: null },
    ISOCHRONE,
  );
  const warn = warner(opt);
  assertNetwork(network);
  const { cuts, limit } = isochroneCutoffs(opt.cutoffs);
  assertFlag(opt.polygonOutput, "polygonOutput");
  return opt.polygonOutput ? isochronePolygons(network, origins, opt, cuts, limit, warn) : isochroneLines(network, origins, opt, cuts, limit, warn);
}

async function isochronePolygons(network, origins, opt, cuts, limit, warn) {
  const percentiles = opt.percentiles === null || opt.percentiles === undefined ? 50 : opt.percentiles;
  opt.zoom = whole(opt.zoom);
  cm.assert(cm.checkNumeric(opt.zoom, { lower: 9, upper: 12, len: 1 }), "zoom");
  // a whole number
  opt.zoom = assertInt(opt.zoom, "zoom");
  // the travel-time surface is routed past max(cutoffs) so the outer band
  // is interpolated like the inner ones
  const o = pointsInput(origins, "origins", warn);
  // origins without rows are an error
  if (o.length === 0) throw new RangeError("'origins' has no rows.");
  const modeList = assignMode(opt.mode, opt.modeEgress);
  const departure = assignDeparture(opt.departureDatetime, modeList);
  const lim = streetLimits({ ...opt, maxTripDuration: limit + 10 }, modeList);
  opt.timeWindow = assertCount(opt.timeWindow, "timeWindow", true);
  const pcts = assignPercentiles(percentiles);
  const seed = commonChecks(opt);
  const parts = await network._route(
    "isochrone_polygons", o,
    (olat, olon) => [
      olat, olon, modeList.directModes, modeList.transitMode, modeList.egressMode, Float64Array.from(cuts), Math.round(opt.zoom),
      Int32Array.from(pcts), departure.yyyymmdd, departure.seconds, Math.round(opt.timeWindow), lim.walk, lim.bike, lim.car,
      lim.trip,
      opt.walkSpeed, opt.bikeSpeed, Math.round(opt.maxLts), Math.round(opt.maxRides), Math.round(opt.drawsPerMinute), seed,
    ],
    opt.nThreads, opt.signal,
    // each worker keeps the links of the grid's cells by the modes (public
    // transport links them by the access and the egress mode): a single
    // origin goes back to a worker that has them
    `grid ${Math.round(opt.zoom)} ${modeList.directModes} ${modeList.egressMode}`,
  );
  const [origin, iso, pct, nPolygons, nRings, nPoints, x, y] = merge(parts);
  const coords = multipolygons(nPolygons, nRings, nPoints, x, y);
  const features = new Array(origin.length);
  for (let r = 0; r < origin.length; r++) {
    features[r] = {
      type: "Feature",
      properties: { id: o.ids[origin[r]], isochrone: iso[r], percentile: `p${pct[r]}` },
      geometry: { type: "MultiPolygon", coordinates: coords[r] },
    };
  }
  return { type: "FeatureCollection", features };
}

async function isochroneLines(network, origins, opt, cuts, limit, warn) {
  if (opt.percentiles !== null && opt.percentiles !== undefined) {
    throw new RangeError("Percentiles not supported for line-based isochrones");
  }
  const [edgeIndex, osmId, fromVertex, toVertex, classes, length, walk, car, carSpeed, bicycle, lts, lat, lon, nPoints, x, y] =
    await network._edges(opt.signal);
  const dest = { id: Array.from(edgeIndex, String), lon, lat };
  const ttm = await travelTimeMatrix(network, origins, dest, {
    mode: opt.mode, modeEgress: opt.modeEgress, departureDatetime: opt.departureDatetime, timeWindow: opt.timeWindow,
    maxWalkTime: opt.maxWalkTime, maxBikeTime: opt.maxBikeTime, maxCarTime: opt.maxCarTime, maxTripDuration: limit,
    walkSpeed: opt.walkSpeed, bikeSpeed: opt.bikeSpeed, maxRides: opt.maxRides, maxLts: opt.maxLts,
    drawsPerMinute: opt.drawsPerMinute, seed: opt.seed, nThreads: opt.nThreads, verbose: opt.verbose,
    progress: opt.progress, onWarning: warn, signal: opt.signal,
  });
  // travelTimeMatrix() has already warned about these origins
  const ids = pointsInput(origins, "origins", () => {}).ids;
  const nO = ids.length;
  const nE = edgeIndex.length;
  const originRow = new Map(ids.map((id, i) => [id, i]));
  const edgeRow = new Map(dest.id.map((id, i) => [id, i]));
  const minutes = new Int32Array(nO * nE).fill(NA_INT32);
  const tt = ttm.travel_time_p50;
  for (let k = 0; k < tt.length; k++) {
    minutes[originRow.get(ttm.from_id[k]) * nE + edgeRow.get(ttm.to_id[k])] = tt[k];
  }
  const [origin, edge, time, iso] = rawIsochroneLines(nO, nE, minutes, Float64Array.from(cuts));
  const ends = new Float64Array(nE);
  for (let i = 0, at = 0; i < nE; i++) ends[i] = at += nPoints[i];
  const features = new Array(origin.length);
  for (let r = 0; r < origin.length; r++) {
    const e = edge[r];
    const coords = new Array(nPoints[e]);
    for (let i = 0, p = ends[e] - nPoints[e]; i < nPoints[e]; i++, p++) coords[i] = [x[p], y[p]];
    features[r] = {
      type: "Feature",
      properties: {
        id: ids[origin[r]],
        edge_index: String(edgeIndex[e]),
        osm_id: osmId[e],
        isochrone: iso[r],
        travel_time_p50: time[r],
        from_vertex: fromVertex[e],
        to_vertex: toVertex[e],
        street_class: STREET_CLASSES[classes[e]],
        length: length[e],
        walk: walk[e] === 1,
        car: car[e] === 1,
        car_speed: carSpeed[e],
        bicycle: bicycle[e] === 1,
        bicycle_lts: lts[e],
      },
      geometry: { type: "LineString", coordinates: coords },
    };
  }
  return { type: "FeatureCollection", features };
}

// ---------------------------------------------------------------------------
// Inspecting a network: findSnap(), streetNetworkBbox(),
// streetNetworkToSf(), streetEdges(), transitNetworkToSf(),
// checkTransitAvailability() and getGtfsErrors()

/**
 * Where points snap to the street network: the
 * nearest point of a street the mode may use, first within 300 metres and
 * then within `radius`. Columns `point_id`, `lat`, `lon`, `snap_lat`,
 * `snap_lon`, `distance` (metres; NaN where the point does not snap) and
 * `found`.
 */
export async function findSnap(network, points, options) {
  const opt = optionsObject(options);
  for (const k of Object.keys(opt)) {
    if (!["radius", "mode", "onWarning", "signal"].includes(k)) throw new TypeError(`unknown option '${k}'`);
  }
  const warn = warner(opt);
  assertNetwork(network);
  let radius = opt.radius === undefined ? 1600 : opt.radius;
  const mode = opt.mode === undefined ? "WALK" : opt.mode;
  cm.assert(cm.checkNumeric(radius, { lower: 0, finite: true, maxLen: 1 }), "radius");
  const modes = ["WALK", "BICYCLE", "CAR"];
  cm.assertAnd("mode", cm.checkString(mode), () => cm.checkNames(mode, { subsetOf: modes }));
  // a zero-length radius is an error
  if (new Vec(radius).length === 0) throw new RangeError("'radius' must be a single number.");
  // checkmate lets NA through and R5 then snaps nothing
  if (isNA(radius)) radius = 0;
  const p = pointsInput(points, "points", warn);
  const [snapLat, snapLon, distance, found] = await network._one("find_snap", [p.lat, p.lon, radius, mode], opt.signal);
  return {
    point_id: p.ids,
    lat: p.lat,
    lon: p.lon,
    snap_lat: snapLat,
    snap_lon: snapLon,
    distance,
    found: Array.from(found, (v) => v === 1),
  };
}

/**
 * The bounding box of the street network:
 * The envelope of the street layer. `output` is "polygon" (a GeoJSON
 * Polygon, the default), "bbox" (`[xmin, ymin, xmax, ymax]`, a GeoJSON
 * bbox) or "vector" (`{xmin, ymin, xmax, ymax}`).
 */
export async function streetNetworkBbox(network, output = "polygon") {
  assertNetwork(network);
  const choices = ["polygon", "bbox", "vector"];
  if (!choices.includes(output)) throw new RangeError(`'arg' should be one of ${choices.map((c) => `"${c}"`).join(", ")}`);
  const [xmin, ymin, xmax, ymax] = await network._one("street_bbox", []);
  if (output === "vector") return { xmin, ymin, xmax, ymax };
  if (output === "bbox") return [xmin, ymin, xmax, ymax];
  // the ring of sf::st_as_sfc() of a bbox
  return { type: "Polygon", coordinates: [[[xmin, ymin], [xmax, ymin], [xmax, ymax], [xmin, ymax], [xmin, ymin]]] };
}

/** LineString geometries from `n_points` and flat `x`, `y`. */
function lineCoordinates(nPoints, x, y) {
  const out = new Array(nPoints.length);
  for (let i = 0, p = 0; i < nPoints.length; i++) {
    const c = new Array(nPoints[i]);
    for (let k = 0; k < nPoints[i]; k++, p++) c[k] = [x[p], y[p]];
    out[i] = c;
  }
  return out;
}

/**
 * The street network as GeoJSON:
 * `vertices` (Points with `index`, `park_and_ride`, `bike_sharing`) and
 * `edges` (LineStrings with `edge_index`, `osm_id`, `from_vertex`,
 * `to_vertex`, `street_class`, `length` in metres, `walk`, `car`,
 * `car_speed` in km/h, `bicycle`, `bicycle_lts`), in the network's order.
 */
export async function streetNetworkToSf(network, options) {
  const opt = optionsObject(options);
  assertNetwork(network);
  const [index, lat, lon, pnr, bs] = await network._one("street_vertices", [], opt.signal);
  const vertices = new Array(index.length);
  for (let i = 0; i < index.length; i++) {
    vertices[i] = {
      type: "Feature",
      properties: { index: index[i], park_and_ride: pnr[i] === 1, bike_sharing: bs[i] === 1 },
      geometry: { type: "Point", coordinates: [lon[i], lat[i]] },
    };
  }
  const [edgeIndex, osmId, fromVertex, toVertex, classes, length, walk, car, carSpeed, bicycle, lts, , , nPoints, x, y] =
    await network._edges(opt.signal);
  const lines = lineCoordinates(nPoints, x, y);
  const edges = new Array(edgeIndex.length);
  for (let e = 0; e < edgeIndex.length; e++) {
    edges[e] = {
      type: "Feature",
      properties: {
        edge_index: edgeIndex[e],
        osm_id: osmId[e],
        from_vertex: fromVertex[e],
        to_vertex: toVertex[e],
        street_class: STREET_CLASSES[classes[e]],
        length: length[e],
        walk: walk[e] === 1,
        car: car[e] === 1,
        car_speed: carSpeed[e],
        bicycle: bicycle[e] === 1,
        bicycle_lts: lts[e],
      },
      geometry: { type: "LineString", coordinates: lines[e] },
    };
  }
  return {
    vertices: { type: "FeatureCollection", features: vertices },
    edges: { type: "FeatureCollection", features: edges },
  };
}

/**
 * The ids of streetEdges(): whole numbers, or one text as `edge_id_list` of
 * an itinerary holds ("[12, 14, 20]", "[]").
 */
function edgeIdsInput(edgeIds) {
  const v = new Vec(edgeIds);
  if (v.type === "character") {
    // the text may come as the column does, in an array of one
    const text = v.length === 1 ? v.values[0] : edgeIds;
    assertString(text, "edgeIds");
    if (!/^\s*\[\s*([0-9]+(\s*,\s*[0-9]+)*)?\s*\]\s*$/.test(text)) {
      fail("edgeIds", `Must be whole numbers, or one string of them as in 'edge_id_list' ("[12, 14, 20]"), not "${text}"`);
    }
    edgeIds = (text.match(/[0-9]+/g) ?? []).map(Number);
  }
  return Uint32Array.from(assertIntegerish(edgeIds, "edgeIds", { lower: 0 }) ?? []);
}

/**
 * The name, number, destination, class and length of the street edges
 * `edgeIds` (edge numbers, or an `edge_id_list` of an itinerary), as an
 * array of rows in the order given; see index.d.ts.
 */
export async function streetEdges(network, edgeIds, options) {
  const opt = withDefaults(options, {}, []);
  const warn = warner(opt);
  assertNetwork(network);
  const ids = edgeIdsInput(edgeIds);
  const [edgeId, osmId, name, ref, destination, destinationRef, junctionRef, highway, classes, roundabout, ramp, length, ...road] =
    await network._one("street_edge_attributes", [ids], opt.signal);
  if (!network.info().street_names) {
    warn("The network was built without street names: the columns 'name' to 'highway' are null and 'ramp' is false whatever the street. Build it with buildNetwork({ ..., streetNames: true }).");
  }
  // on a network with road features
  const [surface, toll, ferry, unpaved] = road;
  const marks = (i) => (surface ? { surface: surface[i], toll: toll[i] === 1, ferry: ferry[i] === 1, unpaved: unpaved[i] === 1 } : {});
  const rows = new Array(edgeId.length);
  for (let i = 0; i < rows.length; i++) {
    rows[i] = {
      edge_id: edgeId[i], osm_id: osmId[i], name: name[i], ref: ref[i], destination: destination[i],
      destination_ref: destinationRef[i], junction_ref: junctionRef[i], highway: highway[i], class: classes[i],
      roundabout: roundabout[i] === 1, ramp: ramp[i] === 1, length_m: length[i], ...marks(i),
    };
  }
  return rows;
}

/**
 * The public transport network as GeoJSON: `stops` (Points with `stop_index`, `stop_id`,
 * `stop_name`, `linked_to_street`; a stop not linked to the streets has a
 * null geometry) and `routes` (one LineString per trip pattern, with
 * `agency_id`, `agency_name`, `route_id`, `long_name`, `short_name` and
 * `mode`; patterns without a line are left out, and a line whose points
 * are all the same is the Point sf::st_make_valid() makes of it).
 */
export async function transitNetworkToSf(network, options) {
  const opt = optionsObject(options);
  assertNetwork(network);
  const [agencyId, agencyName, routeId, longName, shortName, mode, nPoints, x, y] = await network._one("transit_routes", [], opt.signal);
  const lines = lineCoordinates(nPoints, x, y);
  const routes = [];
  for (let i = 0; i < lines.length; i++) {
    const c = lines[i];
    if (c.length === 0) continue;
    const point = c.every((q) => q[0] === c[0][0] && q[1] === c[0][1]);
    routes.push({
      type: "Feature",
      properties: {
        agency_id: agencyId[i],
        agency_name: agencyName[i],
        route_id: routeId[i],
        long_name: longName[i],
        short_name: shortName[i],
        mode: mode[i],
      },
      geometry: point ? { type: "Point", coordinates: c[0] } : { type: "LineString", coordinates: c },
    });
  }
  const [stopIndex, stopId, stopName, lat, lon, linked] = await network._one("transit_stops", [], opt.signal);
  const stops = new Array(stopIndex.length);
  for (let i = 0; i < stopIndex.length; i++) {
    stops[i] = {
      type: "Feature",
      properties: { stop_index: stopIndex[i], stop_id: stopId[i], stop_name: stopName[i], linked_to_street: linked[i] === 1 },
      geometry: linked[i] === 1 ? { type: "Point", coordinates: [lon[i], lat[i]] } : null,
    };
  }
  return {
    stops: { type: "FeatureCollection", features: stops },
    routes: { type: "FeatureCollection", features: routes },
  };
}

/**
 * The trip patterns and timetables of the network as tables (arrays of
 * rows): `patterns`, `pattern_stops`, `trips`, `frequencies` and, with
 * `stopTimes`, `stop_times` (null without); see index.d.ts.
 */
export async function transitPatterns(network, options) {
  const opt = withDefaults(options, { stopTimes: false }, []);
  assertNetwork(network);
  assertFlag(opt.stopTimes, "stopTimes");
  const [p, s, t, st, f] = await network._one("transit_patterns", [opt.stopTimes], opt.signal);
  const direction = (d) => (d >= 0 ? d : null);
  const patterns = new Array(p[0].length);
  for (let i = 0; i < patterns.length; i++) {
    patterns[i] = {
      pattern: p[0][i], route_id: p[1][i], direction_id: direction(p[2][i]), mode: p[3][i],
      n_stops: p[4][i], n_trips: p[5][i], shape_id: p[6][i],
    };
  }
  const patternStops = new Array(s[0].length);
  for (let i = 0; i < patternStops.length; i++) {
    patternStops[i] = {
      pattern: s[0][i], stop_sequence: s[1][i], stop_id: s[2][i], pickup: s[3][i] === 1, dropoff: s[4][i] === 1,
      shape_dist: Number.isNaN(s[5][i]) ? null : s[5][i],
    };
  }
  const trips = new Array(t[0].length);
  for (let i = 0; i < trips.length; i++) {
    trips[i] = {
      trip_id: t[0][i], pattern: t[1][i], service_id: t[2][i], direction_id: direction(t[3][i]),
      first_departure: t[4][i], last_arrival: t[5][i], frequency: t[6][i] === 1,
    };
  }
  let stopTimes = null;
  if (st) {
    stopTimes = new Array(st[0].length);
    for (let i = 0; i < stopTimes.length; i++) {
      stopTimes[i] = { trip_id: st[0][i], pattern: st[1][i], stop_sequence: st[2][i], arrival: st[3][i], departure: st[4][i] };
    }
  }
  const frequencies = new Array(f[0].length);
  for (let i = 0; i < frequencies.length; i++) {
    frequencies[i] = { trip_id: f[0][i], pattern: f[1][i], start: f[2][i], end: f[3][i], headway: f[4][i], exact_times: f[5][i] === 1 };
  }
  return { patterns, pattern_stops: patternStops, trips, frequencies, stop_times: stopTimes };
}

// ---------------------------------------------------------------------------
// Demand on public transport

/** The demand checked: the rows of the origins and of the destinations of each pair, and its trips. */
function demandInput(demand, o, d) {
  const shape = "Must be an object of columns {from_id, to_id, trips} or an array of {from_id, to_id, trips} objects";
  if (demand === null || typeof demand !== "object") fail("demand", shape, TypeError);
  const missing = Array.isArray(demand) ? [] : ["from_id", "to_id", "trips"].filter((c) => demand[c] === undefined);
  if (missing.length) {
    fail("demand", `Names must include the elements {'from_id','to_id','trips'}, but is missing elements {${missing.map((c) => `'${c}'`).join(",")}}`);
  }
  const cols = {};
  for (const c of ["from_id", "to_id", "trips"]) {
    const col = column(demand, c);
    if (col === null || typeof col !== "object" || typeof col.length !== "number") fail(`demand.${c}`, "Must be an array", TypeError);
    cols[c] = col;
  }
  const n = cols.trips.length;
  if (cols.from_id.length !== n || cols.to_id.length !== n) fail("demand", "Columns 'from_id', 'to_id' and 'trips' must have the same length");
  const trips = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    const v = cols.trips[i];
    if (v !== null && v !== undefined && typeof v !== "number") fail("demand.trips", "Must be of type 'numeric'", TypeError);
    if (typeof v !== "number" || !Number.isFinite(v) || v < 0) {
      fail("demand.trips", `Must be finite numbers that are not negative; row ${i + 1} is not`);
    }
    trips[i] = v;
  }
  const rows = (name, points, what) => {
    const index = new Map(points.ids.map((id, k) => [id, k]));
    const out = new Int32Array(n);
    const unknown = [];
    for (let i = 0; i < n; i++) {
      const v = cols[name][i];
      if (v === null || v === undefined || (typeof v === "number" && Number.isNaN(v))) fail(`demand.${name}`, "Contains missing values");
      const id = typeof v === "string" ? v : String(v);
      const k = index.get(id);
      if (k === undefined) unknown.push(id);
      else out[i] = k;
    }
    if (unknown.length) {
      const names = uniq(unknown);
      const q = names.slice(0, 5).map((i) => `"${i}"`);
      const vals = q.length <= 2 ? q.join(" and ") : `${q.slice(0, -1).join(", ")}, and ${q[q.length - 1]}`;
      const more = names.length > 5 ? ` and ${names.length - 5} more` : "";
      throw new RangeError(`'demand.${name}' has ${names.length} id(s) that are not in '${what}.id': ${vals}${more}.`);
    }
    return out;
  };
  const from = rows("from_id", o, "origins");
  const to = rows("to_id", d, "destinations");
  const seen = new Set();
  for (let i = 0; i < n; i++) {
    const key = from[i] * d.length + to[i];
    if (seen.has(key)) {
      throw new RangeError(
        `'demand' must have each pair of 'from_id' and 'to_id' once: "${o.ids[from[i]]}" to "${d.ids[to[i]]}" is there more than once (row ${i + 1}). Add the trips of the pair up first.`,
      );
    }
    seen.add(key);
  }
  return { from, to, trips };
}

const VEHICLE_MODES = ["TRAM", "SUBWAY", "RAIL", "BUS", "FERRY", "CABLE_CAR", "GONDOLA", "FUNICULAR"];
const CAPACITY_COLUMNS = ["route_id", "direction_id", "mode", "capacity"];

/**
 * The capacity of the vehicles checked, as the engine takes it: one number
 * (NaN for none) and the columns of a table (route_id, "" in the rows of a
 * mode; direction_id, -1 for both directions; mode, "" in the rows of a
 * route; capacity).
 */
function capacityInput(capacity) {
  if (capacity === null || capacity === undefined) return [NaN, [], new Int32Array(0), [], new Float64Array(0)];
  const shape = "Must be a positive number, or an object of columns {route_id, direction_id, mode, capacity} or an array of such objects";
  if (typeof capacity === "number") {
    if (!(Number.isFinite(capacity) && capacity > 0)) fail("capacity", "Must be a positive finite number");
    return [capacity, [], new Int32Array(0), [], new Float64Array(0)];
  }
  if (capacity === null || typeof capacity !== "object") fail("capacity", shape, TypeError);
  if (Array.isArray(capacity) && capacity.length === 0) fail("capacity", "Must have at least 1 row");
  const keys = new Set();
  if (Array.isArray(capacity)) {
    for (const r of capacity) {
      if (r === null || typeof r !== "object" || Array.isArray(r)) fail("capacity", shape, TypeError);
      for (const k of Object.keys(r)) keys.add(k);
    }
  } else {
    for (const k of Object.keys(capacity)) keys.add(k);
  }
  const extra = [...keys].filter((k) => !CAPACITY_COLUMNS.includes(k));
  if (extra.length) {
    fail("capacity", `Names must be a subset of {'route_id','direction_id','mode','capacity'}, but has extra elements {${extra.map((c) => `'${c}'`).join(",")}}`);
  }
  if (!keys.has("capacity") || !(keys.has("route_id") || keys.has("mode"))) {
    fail("capacity", "Names must include 'capacity' and one of {'route_id','mode'}");
  }
  const col = (name) => {
    if (!keys.has(name)) return null;
    const c = column(capacity, name);
    if (c === null || typeof c !== "object" || typeof c.length !== "number") fail(`capacity.${name}`, "Must be an array", TypeError);
    return c;
  };
  const caps = col("capacity");
  const n = caps.length;
  for (const name of ["route_id", "direction_id", "mode"]) {
    const c = col(name);
    if (c !== null && c.length !== n) fail("capacity", `Column '${name}' must have as many values as 'capacity'`);
  }
  if (n === 0) fail("capacity", "Must have at least 1 row");
  const missing = (v) => v === null || v === undefined || (typeof v === "number" && Number.isNaN(v));
  const value = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    const v = caps[i];
    if (!missing(v) && typeof v !== "number") fail("capacity.capacity", "Must be of type 'numeric'", TypeError);
    if (typeof v !== "number" || !Number.isFinite(v) || v <= 0) fail("capacity.capacity", `Must be positive finite numbers; row ${i + 1} is not`);
    value[i] = v;
  }
  const texts = (name) => {
    const c = col(name);
    const out = new Array(n).fill(null);
    if (c === null) return out;
    for (let i = 0; i < n; i++) {
      if (missing(c[i])) continue;
      const v = String(c[i]);
      if (v === "") fail(`capacity.${name}`, `Must not be empty strings; row ${i + 1} is`);
      out[i] = v;
    }
    return out;
  };
  const routes = texts("route_id");
  const modes = texts("mode").map((m) => (m === null ? null : m.toUpperCase()));
  modes.forEach((m, i) => {
    if (m !== null && !VEHICLE_MODES.includes(m)) {
      fail("capacity.mode", `Must be a public transport mode (${VEHICLE_MODES.join(", ")}); row ${i + 1} is '${m}'`);
    }
  });
  const directions = new Int32Array(n).fill(-1);
  const d = col("direction_id");
  if (d !== null) {
    for (let i = 0; i < n; i++) {
      if (missing(d[i])) continue;
      if (typeof d[i] !== "number") fail("capacity.direction_id", "Must be of type 'numeric'", TypeError);
      if (d[i] !== 0 && d[i] !== 1) fail("capacity.direction_id", `Must be 0, 1 or missing; row ${i + 1} is not`);
      directions[i] = d[i];
    }
  }
  const seen = new Set();
  for (let i = 0; i < n; i++) {
    const [r, m] = [routes[i], modes[i]];
    if ((r === null) === (m === null)) {
      throw new RangeError(`Each row of 'capacity' must have a route_id or a mode, one of the two; row ${i + 1} has ${r !== null ? "both" : "neither"}.`);
    }
    if (m !== null && directions[i] >= 0) {
      throw new RangeError(`A row of a mode in 'capacity' is for both directions: leave 'direction_id' missing in row ${i + 1}.`);
    }
    const key = r !== null ? `route\r${r}\r${directions[i]}` : `mode\r${m}`;
    if (seen.has(key)) {
      throw new RangeError(`'capacity' must have each route_id and direction_id once, and each mode once: row ${i + 1} repeats an earlier row.`);
    }
    seen.add(key);
  }
  return [NaN, routes.map((r) => r ?? ""), directions, modes.map((m) => m ?? ""), value];
}

/**
 * A table of demand loaded on the public transport network, as four
 * tables (arrays of rows): `segments`, `stops`, `routes` and `pairs`, and
 * `trips` with `byTrip`; see index.d.ts. On a network with workers, the
 * origins (or destinations) are shared out among them.
 */
export async function assignDemand(network, demand, origins, destinations, options) {
  const opt = withDefaults(options, { method: "shortest", mode: ["WALK", "TRANSIT"], timeWindow: 60, waitFactor: 0.5, byTrip: false, capacity: null, capacityLimit: false }, [
    "modeEgress", "departureDatetime", "maxWalkTime", "maxBikeTime", "maxCarTime", "maxTripDuration", "walkSpeed",
    "bikeSpeed", "maxRides", "maxLts", "nThreads", "verbose", "progress",
  ]);
  const warn = warner(opt);
  const o = pointsInput(origins, "origins", warn);
  const d = pointsInput(destinations, "destinations", warn);
  destinationIds(d);
  if (typeof opt.method !== "string") fail("method", "Must be of type 'string'", TypeError);
  if (opt.method !== "shortest" && opt.method !== "frequency_share") {
    throw new RangeError(`'method' must be "shortest" or "frequency_share", not "${opt.method}".`);
  }
  if (typeof opt.waitFactor !== "number") fail("waitFactor", "Must be of type 'number'", TypeError);
  if (!(Number.isFinite(opt.waitFactor) && opt.waitFactor > 0)) fail("waitFactor", "Must be a positive number");
  if (opt.method === "shortest" && opt.waitFactor !== 0.5) {
    throw new RangeError(
      `'waitFactor' is an option of method "frequency_share": with method "shortest" the waits are those of the timetable. Leave it at 0.5.`,
    );
  }
  assertFlag(opt.byTrip, "byTrip");
  if (opt.method === "frequency_share" && opt.byTrip) {
    throw new RangeError(
      `'byTrip' is an option of method "shortest": with method "frequency_share" the passengers of a stop are shared among lines by their frequencies, and no passenger is on a given trip.`,
    );
  }
  const cap = capacityInput(opt.capacity);
  assertFlag(opt.capacityLimit, "capacityLimit");
  if (opt.method === "frequency_share" && opt.capacityLimit) {
    throw new RangeError(
      `'capacityLimit' is an option of method "shortest": with method "frequency_share" the passengers of a stop are shared among lines by their frequencies, and no passenger is on a given vehicle.`,
    );
  }
  if (opt.capacityLimit && (opt.capacity === null || opt.capacity === undefined)) {
    throw new RangeError(`'capacityLimit' limits the loads to the capacity of the vehicles: give 'capacity'.`);
  }
  const dem = demandInput(demand, o, d);
  const modeList = assignMode(opt.mode, opt.modeEgress);
  if (!modeList.transit) {
    unsupported(`An assignment by ${modeList.directModes} alone (the demand is loaded on public transport: add "TRANSIT" to 'mode')`);
  }
  const departure = assignDeparture(opt.departureDatetime, modeList);
  assertNetwork(network);
  await checkTransitAvailabilityOnDate(network, departure, warn, opt.signal);
  const lim = streetLimits(opt, modeList);
  opt.timeWindow = assertCount(opt.timeWindow, "timeWindow", true);
  checkSpeed(opt.walkSpeed, "walk");
  checkSpeed(opt.bikeSpeed, "bike");
  opt.maxRides = assertCount(opt.maxRides, "maxRides", true);
  if (opt.method === "frequency_share" && opt.maxRides > 8) {
    throw new RangeError(`'maxRides' must be at most 8 with method "frequency_share", not ${opt.maxRides}.`);
  }
  checkMaxLts(opt.maxLts);
  checkThreads(opt.nThreads);
  assertFlag(opt.verbose, "verbose");
  assertFlag(opt.progress, "progress");
  // the origins (shortest) or destinations (frequency_share) with demand,
  // which the workers share out; the tables do not depend on the workers
  const units = new Set();
  const by = opt.method === "shortest" ? dem.from : dem.to;
  for (let i = 0; i < by.length; i++) if (dem.trips[i] > 0) units.add(by[i]);
  // with the limit the vehicles are followed in time order over all the
  // demand at once: one worker (or inline), never shared out
  const [s, st, r, p, tr] = await network._assign([
    o.lat, o.lon, d.lat, d.lon, dem.from, dem.to, dem.trips, opt.method, modeList.accessMode, modeList.transitMode,
    modeList.egressMode, departure.yyyymmdd, departure.seconds, Math.round(opt.timeWindow), lim.walk, lim.bike, lim.car,
    lim.trip, opt.walkSpeed, opt.bikeSpeed, Math.round(opt.maxRides), Math.round(opt.maxLts), opt.waitFactor, opt.byTrip,
    ...cap, opt.capacityLimit,
  ], opt.capacityLimit ? 1 : units.size, opt.nThreads, opt.signal);
  const table = (cols, names, missing) => {
    const rows = new Array(cols[0].length);
    for (let i = 0; i < rows.length; i++) {
      const row = {};
      for (let k = 0; k < names.length; k++) row[names[k]] = missing.includes(names[k]) ? orNull(cols[k][i]) : cols[k][i];
      rows[i] = row;
    }
    return rows;
  };
  // with a capacity, two columns more in segments and trips, three in
  // routes; with the limit, denied_boardings and denied_travellers at the
  // end of the four tables of loads and three columns more in pairs
  const capacityCols = s.length > 7 ? ["capacity", "load_factor"] : [];
  const denied = opt.capacityLimit ? ["denied_boardings", "denied_travellers"] : [];
  const segments = table(s, ["pattern", "route_id", "direction_id", "stop_sequence", "from_stop_id", "to_stop_id", "load", ...capacityCols, ...denied], ["direction_id", ...capacityCols]);
  const stops = table(st, ["stop_id", "boardings", "alightings", "transfers_in", "first_boardings", ...denied], []);
  const routes = table(r, [
    "route_id", "direction_id", "boardings", "passenger_km", "passenger_hours", "max_load", "max_load_from_stop_id",
    "max_load_to_stop_id", ...(capacityCols.length ? ["max_load_factor", "max_load_factor_from_stop_id", "max_load_factor_to_stop_id"] : []),
    ...denied,
  ], ["direction_id", "passenger_km", "max_load_factor"]);
  const means = ["travel_time", "rides", "wait_time", "walk_time", "ride_time"];
  const extra = opt.capacityLimit ? ["denied", "not_served", "extra_time"] : [];
  const pairs = table(p, ["from_id", "to_id", "trips", "assigned", "direct", "unassigned", ...means, ...extra], [...means, "extra_time"]);
  for (const row of pairs) {
    row.from_id = o.ids[row.from_id];
    row.to_id = d.ids[row.to_id];
  }
  if (!tr) return { segments, stops, routes, pairs };
  const trips = table(tr, [
    "pattern", "route_id", "direction_id", "trip_id", "frequency_start", "stop_sequence", "from_stop_id", "to_stop_id",
    "departure", "load", ...capacityCols, ...denied,
  ], ["direction_id", "frequency_start", ...capacityCols]);
  return { segments, stops, routes, pairs, trips };
}

/** A single date, a "YYYY-MM-DD" string or a Date (its local date), as the number yyyymmdd. */
function supplyDate(date) {
  if (!(typeof date === "string" || date instanceof Date)) {
    throw new TypeError("'date' must be a single \"YYYY-MM-DD\" string or a Date.");
  }
  const [{ y, mo, d }] = parseDates(date, "date");
  return y * 10000 + mo * 100 + d;
}

/** A time of day "HH:MM" or "HH:MM:SS" (hours can pass 24) in seconds. */
function timeOfDay(x, what) {
  const m = typeof x === "string" ? /^(\d{1,3}):([0-5]\d)(?::([0-5]\d))?$/.exec(x) : null;
  if (!m) {
    const shown = typeof x === "string" ? `"${x}"` : typeof x;
    throw new RangeError(`'timeBands': the ${what} of every band must be a time of day. Use "HH:MM" or "HH:MM:SS" (hours can pass 24), not ${shown}.`);
  }
  return Number(m[1]) * 3600 + Number(m[2]) * 60 + Number(m[3] || 0);
}

/** The bands of `timeBands` as two Int32Arrays of seconds (empty for the single band of the whole day). */
function supplyBands(timeBands) {
  if (timeBands === null || timeBands === undefined) return [new Int32Array(0), new Int32Array(0)];
  const shape = "'timeBands' must be an array of [start, end] pairs or of { start, end } objects.";
  if (!Array.isArray(timeBands)) throw new TypeError(shape);
  if (timeBands.length === 0) throw new RangeError("'timeBands' must have at least one band (leave it out for the whole day in one band).");
  const pairs = timeBands.map((b) => {
    if (Array.isArray(b) && b.length === 2) return b;
    if (b !== null && typeof b === "object" && !Array.isArray(b) && "start" in b && "end" in b) return [b.start, b.end];
    throw new TypeError(shape);
  });
  return [Int32Array.from(pairs, (b) => timeOfDay(b[0], "start")), Int32Array.from(pairs, (b) => timeOfDay(b[1], "end"))];
}

const orNull = (x) => (Number.isNaN(x) ? null : x);

/**
 * What the timetable offers on a date, per route and direction (or
 * route, or trip pattern) and time band, as an array of rows: trips,
 * headways, running times, distance, speed, vehicle-hours and
 * vehicle-kilometres, and a planning estimate of the cycle time and of the
 * vehicles; see index.d.ts.
 */
export async function transitSupply(network, options) {
  const opt = withDefaults(options, { date: undefined, timeBands: null, by: ["route_id", "direction_id"], layover: 600 }, []);
  assertNetwork(network);
  const day = supplyDate(opt.date);
  const [bandStart, bandEnd] = supplyBands(opt.timeBands);
  const names = typeof opt.by === "string" ? [opt.by] : Array.isArray(opt.by) ? opt.by : [];
  let group = null;
  if (names.length === 2 && names.includes("route_id") && names.includes("direction_id")) group = "route_direction";
  else if (names.length === 1 && names[0] === "route_id") group = "route";
  else if (names.length === 1 && names[0] === "pattern") group = "pattern";
  if (group === null) throw new RangeError("'by' must be [\"route_id\", \"direction_id\"], \"route_id\" or \"pattern\".");
  opt.layover = assertCount(opt.layover, "layover");
  const warn = warner(opt);
  const c = await network._one("transit_supply", [day, bandStart, bandEnd, group, opt.layover], opt.signal);
  if (typeof c[23] === "string") {
    warn(`${c[23]} Use by: "pattern" for rows of one direction, and transitVehicles() for the vehicles the timetable needs.`);
  }
  const rows = new Array(c[1].length);
  for (let i = 0; i < rows.length; i++) {
    const row = {};
    if (c[0]) row.pattern = c[0][i];
    row.route_id = c[1][i];
    row.route_short_name = c[2][i];
    row.mode = c[3][i];
    if (c[4]) row.direction_id = orNull(c[4][i]);
    row.band = c[5][i];
    row.band_start = c[6][i];
    row.band_end = c[7][i];
    row.trips = c[8][i];
    row.first_departure = c[9][i];
    row.last_departure = c[10][i];
    row.headway_mean = orNull(c[11][i]);
    row.headway_max = orNull(c[12][i]);
    row.running_time_median = c[13][i];
    row.running_time_p10 = c[14][i];
    row.running_time_p90 = c[15][i];
    row.distance = orNull(c[16][i]);
    row.speed_kmh = orNull(c[17][i]);
    row.vehicle_hours = c[18][i];
    row.vehicle_km = orNull(c[19][i]);
    row.cycle_time = orNull(c[20][i]);
    row.vehicles = orNull(c[21][i]);
    row.cycle_assumed = c[22][i] < 0 ? null : c[22][i] === 1;
    rows[i] = row;
  }
  return rows;
}

// ---------------------------------------------------------------------------
// Public transport scenarios

// The keys of a modification, as the property of the object the user
// gives and the name used in messages. One table for every spelling.
const MODIFICATION_KEYS = [
  "type", "routeId", "factor", "directionId", "pattern", "tripId", "start", "end", "fromStopId", "toStopId",
  "stops", "headways", "speed", "times", "dwell", "mode", "routeShortName", "serviceId", "via",
];
// The keys each type takes besides `type`.
const SELECTION_KEYS = ["routeId", "directionId", "pattern", "tripId", "start", "end"];
const MODIFICATION_TYPES = {
  scale_frequency: [...SELECTION_KEYS, "factor"],
  remove_trips: SELECTION_KEYS,
  adjust_speed: [...SELECTION_KEYS, "factor", "fromStopId", "toStopId"],
  add_stops: ["stops"],
  add_route: ["routeId", "stops", "headways", "speed", "times", "dwell", "mode", "routeShortName", "directionId", "serviceId"],
  reroute: [...SELECTION_KEYS, "fromStopId", "toStopId", "via", "speed", "times", "dwell"],
};
const NEW_STOP_KEYS = ["stopId", "lat", "lon", "stopName"];
const HEADWAY_KEYS = ["start", "end", "headway"];
const ROUTE_MODES = ["BUS", "TRAM", "SUBWAY", "RAIL", "FERRY", "CABLE_CAR", "GONDOLA", "FUNICULAR"];
// the same keys as the scenario file of the command line spells them
const MODIFICATION_FILE_KEYS = {
  route_id: "routeId", direction_id: "directionId", trip_id: "tripId", from_stop_id: "fromStopId", to_stop_id: "toStopId",
  route_short_name: "routeShortName", service_id: "serviceId",
};
const ROW_FILE_KEYS = { stop_id: "stopId", stop_name: "stopName" };

/**
 * Whether `v` is a whole number of at least `lowest`, within the tolerance
 * of the other whole-number options (whole() gives the number).
 */
const isWholeFrom = (v, lowest) => isNumber(v) && Math.abs(v) <= INT_MAX && isIntegerish(v) && Math.round(v) >= lowest;

/**
 * One modification of a scenario, checked, as the array the engine takes.
 * A key may be spelled as in the scenario file of the command line
 * (`route_id` for `routeId`), once: messages name it as it was given.
 */
function scenarioModification(modification, where) {
  if (modification === null || typeof modification !== "object" || Array.isArray(modification)) {
    throw new TypeError(`'${where}' must be an object such as { type: "scale_frequency", routeId: "10", factor: 2 }.`);
  }
  const m = {};
  const spelled = {};
  for (const k of Object.keys(modification)) {
    const key = Object.hasOwn(MODIFICATION_FILE_KEYS, k) ? MODIFICATION_FILE_KEYS[k] : k;
    if (!MODIFICATION_KEYS.includes(key)) {
      throw new TypeError(`'${where}': unknown key '${k}' (the keys are ${MODIFICATION_KEYS.join(", ")}; those of the command line's scenario file, ${Object.keys(MODIFICATION_FILE_KEYS).join(", ")}, are accepted too).`);
    }
    if (Object.hasOwn(spelled, key)) {
      throw new TypeError(`'${where}': '${spelled[key]}' and '${k}' are two spellings of the same key; give one of them.`);
    }
    spelled[key] = k;
    m[key] = modification[k];
  }
  const name = (k) => spelled[k] ?? k;
  const given = (k) => m[k] !== undefined && m[k] !== null;
  if (!Object.hasOwn(MODIFICATION_TYPES, m.type)) {
    throw new RangeError(`'${where}.type' must be ${Object.keys(MODIFICATION_TYPES).map((t) => `"${t}"`).join(", ").replace(/, ([^,]*)$/, " or $1")}.`);
  }
  const takes = (k) => MODIFICATION_TYPES[m.type].includes(k);
  for (const k of MODIFICATION_KEYS) {
    if (k === "type" || !given(k) || takes(k)) continue;
    if (k === "factor" && m.type === "remove_trips") throw new TypeError(`'${where}': remove_trips takes no factor.`);
    if (k === "fromStopId" || k === "toStopId") throw new TypeError(`'${where}': only adjust_speed and reroute take '${name(k)}'.`);
    throw new TypeError(`'${where}': ${m.type} takes no '${name(k)}'.`);
  }
  const ids = (k, required) => {
    if (!given(k) && !required) return [];
    const values = typeof m[k] === "string" ? [m[k]] : Array.isArray(m[k]) ? m[k] : null;
    if (!values || values.length === 0 || !values.every((v) => typeof v === "string" && v !== "")) {
      throw new TypeError(`'${where}.${name(k)}' must be a string or an array of strings, the ids.`);
    }
    return [...new Set(values)];
  };
  const clock = (value, name) => {
    const t = typeof value === "string" ? /^(\d{1,3}):([0-5]\d)(?::([0-5]\d))?$/.exec(value) : null;
    if (!t) throw new RangeError(`'${name}' must be a time of day: a "HH:MM" or "HH:MM:SS" string (hours can pass 24).`);
    return Number(t[1]) * 3600 + Number(t[2]) * 60 + Number(t[3] || 0);
  };
  const text = (k, required) => {
    if (!given(k) && !required) return "";
    if (typeof m[k] !== "string" || m[k] === "") throw new TypeError(`'${where}.${k}' must be a string.`);
    return m[k];
  };
  // the stops of a line, in order (repeats allowed)
  const line = (k, atLeast) => {
    if (!given(k) && atLeast === 0) return [];
    if (!Array.isArray(m[k]) || m[k].length < atLeast || !m[k].every((v) => typeof v === "string" && v !== "")) {
      throw new TypeError(`'${where}.${k}' must be an array of strings, stop ids${atLeast > 0 ? `, at least ${atLeast} of them` : ""}.`);
    }
    return m[k];
  };
  // speed or times, one of the two; and the dwell
  const stretches = (nStops) => {
    if (given("speed") === given("times")) throw new RangeError(`'${where}': give 'speed' (km/h) or 'times' (the seconds of each stretch between two stops), one of the two.`);
    let dwell = NaN;
    if (given("dwell")) {
      if (!isWholeFrom(m.dwell, 0)) throw new RangeError(`'${where}.dwell' must be a whole number of seconds, from 0.`);
      dwell = whole(m.dwell);
    }
    if (given("speed")) {
      if (!(typeof m.speed === "number" && Number.isFinite(m.speed) && m.speed > 0)) throw new RangeError(`'${where}.speed' must be a positive number, in km/h.`);
      return [m.speed, null, dwell];
    }
    const times = Array.isArray(m.times) ? m.times : ArrayBuffer.isView(m.times) ? Array.from(m.times) : null;
    if (!times || times.length === 0 || !times.every((v) => isWholeFrom(v, 1))) {
      throw new RangeError(`'${where}.times' must be an array of whole numbers of seconds, above 0.`);
    }
    if (times.length !== nStops - 1) throw new RangeError(`'${where}.times' must have one time for each stretch between two stops: ${nStops - 1}, not ${times.length}.`);
    return [NaN, times.map(whole), dwell];
  };
  const rows = (k, keys, example) => {
    const ok = Array.isArray(m[k]) && m[k].length > 0 && m[k].every((r) => r !== null && typeof r === "object" && !Array.isArray(r));
    if (!ok) throw new TypeError(`'${where}.${k}' must be an array of objects such as ${example}.`);
    // a row may spell its keys as the scenario file of the command line does
    return m[k].map((r, i) => {
      const row = {};
      for (const spelling of Object.keys(r)) {
        const key = Object.hasOwn(ROW_FILE_KEYS, spelling) ? ROW_FILE_KEYS[spelling] : spelling;
        if (!keys.includes(key)) throw new TypeError(`'${where}.${k}[${i}]': unknown key '${spelling}' (the keys are ${keys.join(", ")}).`);
        if (Object.hasOwn(row, key)) throw new TypeError(`'${where}.${k}[${i}]': '${key}' is spelling in two spellings; give one of them.`);
        row[key] = r[spelling];
      }
      return row;
    });
  };
  const direction = () => {
    if (!given("directionId")) return NaN;
    if (m.directionId !== 0 && m.directionId !== 1) throw new RangeError(`'${where}.${name("directionId")}' must be 0 or 1.`);
    return m.directionId;
  };

  if (m.type === "add_stops") {
    const stops = rows("stops", NEW_STOP_KEYS, '{ stopId: "new:1", lat: -23.55, lon: -46.63 }');
    stops.forEach((r, i) => {
      const at = `${where}.stops[${i}]`;
      if (typeof r.stopId !== "string" || r.stopId === "") throw new TypeError(`'${at}.stopId' must be a string, the id.`);
      for (const [key, limit] of [["lat", 90], ["lon", 180]]) {
        if (!(typeof r[key] === "number" && Number.isFinite(r[key]) && Math.abs(r[key]) <= limit)) {
          throw new RangeError(`'${at}.${key}' must be a number from -${limit} to ${limit}.`);
        }
      }
      if (r.stopName !== undefined && r.stopName !== null && typeof r.stopName !== "string") throw new TypeError(`'${at}.stopName' must be a string.`);
    });
    if (new Set(stops.map((r) => r.stopId)).size !== stops.length) throw new RangeError(`'${where}.stops': each stopId must be given once.`);
    return ["add_stops", [], NaN, [], [], NaN, NaN, NaN, "", "",
      stops.map((r) => r.stopId), stops.map((r) => r.lat), stops.map((r) => r.lon), stops.map((r) => r.stopName ?? ""),
      [], [], [], NaN, null, NaN, "", "", ""];
  }
  if (m.type === "add_route") {
    const route = text("routeId", true);
    const stops = line("stops", 2);
    const periods = rows("headways", HEADWAY_KEYS, '{ start: "06:00", end: "09:00", headway: 600 }').map((r, i) => {
      const at = `${where}.headways[${i}]`;
      const start = clock(r.start, `${at}.start`);
      const end = clock(r.end, `${at}.end`);
      if (start >= end) throw new RangeError(`'${at}.start' must be before its 'end'.`);
      if (!isWholeFrom(r.headway, 1)) throw new RangeError(`'${at}.headway' must be a whole number of seconds, above 0.`);
      return [start, end, whole(r.headway)];
    });
    const [speed, times, dwell] = stretches(stops.length);
    if (given("mode") && !ROUTE_MODES.includes(m.mode)) throw new RangeError(`'${where}.mode' must be one of ${ROUTE_MODES.map((x) => `"${x}"`).join(", ")}.`);
    return ["add_route", [route], direction(), [], [], NaN, NaN, NaN, "", "",
      stops, [], [], [],
      periods.map((p) => p[0]), periods.map((p) => p[1]), periods.map((p) => p[2]),
      speed, times, dwell, given("mode") ? m.mode : "", text("routeShortName", false), text("serviceId", false)];
  }

  const routes = ids("routeId", true);
  const takesFactor = takes("factor");
  if (takesFactor && !(typeof m.factor === "number" && Number.isFinite(m.factor) && m.factor > 0)) {
    throw new RangeError(`'${where}.factor' must be a positive number.`);
  }
  const directionId = direction();
  let patterns = [];
  if (given("pattern")) {
    patterns = typeof m.pattern === "number" ? [m.pattern] : Array.isArray(m.pattern) ? m.pattern : ArrayBuffer.isView(m.pattern) ? Array.from(m.pattern) : [];
    if (patterns.length === 0 || !patterns.every((v) => isWholeFrom(v, 0))) {
      throw new RangeError(`'${where}.pattern' must be a pattern number (from 0) or an array of them.`);
    }
    patterns = [...new Set(patterns.map(whole))];
  }
  const time = (k) => (given(k) ? clock(m[k], `${where}.${k}`) : NaN);
  const start = time("start");
  const end = time("end");
  if (start >= end) throw new RangeError(`'${where}.start' must be before its 'end'.`);
  const stop = (k) => {
    if (!given(k)) return "";
    if (typeof m[k] !== "string" || m[k] === "") throw new TypeError(`'${where}.${name(k)}' must be a string, a stop id.`);
    return m[k];
  };
  const from = stop("fromStopId");
  const to = stop("toStopId");
  const head = [m.type, routes, directionId, patterns, ids("tripId", false), start, end, takesFactor ? m.factor : NaN, from, to];
  if (m.type === "reroute") {
    if (from === "" || to === "") throw new TypeError(`'${where}': reroute needs 'fromStopId' and 'toStopId'.`);
    const via = line("via", 0);
    const [speed, times, dwell] = stretches(via.length + 2);
    return [...head, via, [], [], [], [], [], [], speed, times, dwell, "", "", ""];
  }
  if ((from === "") !== (to === "")) throw new RangeError(`'${where}': '${name("fromStopId")}' and '${name("toStopId")}' must be given together.`);
  return [...head, [], [], [], [], [], [], [], NaN, null, NaN, "", "", ""];
}

/**
 * A new network: `network` with its public transport changed by the
 * modifications, one after the other (more or fewer departures, trips
 * removed, faster or slower running, new stops, new routes, trips sent
 * another way); see index.d.ts.
 */
export async function applyTransitScenario(network, modifications, options) {
  const opt = withDefaults(options, {}, []);
  assertNetwork(network);
  const list = Array.isArray(modifications) ? modifications : [modifications];
  const encoded = list.map((m, i) => scenarioModification(m, Array.isArray(modifications) ? `modifications[${i}]` : "modifications"));
  return await network._scenario(encoded, opt.signal);
}

/**
 * What each modification of the scenarios a network came from did, as an
 * array of rows (none for a network as built); see index.d.ts.
 */
export async function transitScenarioSummary(network, options) {
  const opt = withDefaults(options, {}, []);
  assertNetwork(network);
  const c = await network._one("transit_scenario_summary", [], opt.signal);
  const rows = new Array(c[0].length);
  for (let i = 0; i < rows.length; i++) {
    rows[i] = {
      modification: c[0][i],
      type: c[1][i],
      route_id: c[2][i],
      factor: orNull(c[3][i]),
      patterns: c[4][i],
      stops_added: c[5][i],
      trips_before: c[6][i],
      trips_after: c[7][i],
      departures_before: c[8][i],
      departures_after: c[9][i],
    };
  }
  return rows;
}

/**
 * The vehicles that run the trips of a date, as tables (arrays of rows):
 * `blocks` (the trips of each vehicle), `in_service` (vehicles on a trip
 * along the day) and `summary` (the day of each route and of all); see
 * index.d.ts.
 */
export async function transitVehicles(network, options) {
  const opt = withDefaults(options, { date: undefined, layover: 0, resolution: 300, terminalRadius: 0 }, []);
  assertNetwork(network);
  const day = supplyDate(opt.date);
  opt.layover = assertCount(opt.layover, "layover");
  opt.resolution = assertCount(opt.resolution, "resolution", true);
  assertNumber(opt.terminalRadius, "terminalRadius", { lower: 0, finite: true });
  const [b, t, s] = await network._one("transit_vehicles", [day, opt.layover, opt.resolution, opt.terminalRadius], opt.signal);
  const blocks = new Array(b[0].length);
  for (let i = 0; i < blocks.length; i++) {
    blocks[i] = {
      vehicle: b[0][i], route_id: b[1][i], block_id: b[2][i], trip_id: b[3][i], pattern: b[4][i],
      departure: b[5][i], arrival: b[6][i], from_stop_id: b[7][i], to_stop_id: b[8][i], order: b[9][i],
    };
  }
  const inService = new Array(t[0].length);
  for (let i = 0; i < inService.length; i++) {
    inService[i] = { route_id: t[0][i], time: t[1][i], vehicles: t[2][i] };
  }
  const summary = new Array(s[0].length);
  for (let i = 0; i < summary.length; i++) {
    summary[i] = {
      route_id: s[0][i], trips: s[1][i], vehicles: s[2][i], peak_vehicles: s[3][i], peak_time: orNull(s[4][i]),
      vehicle_hours: s[5][i], layover_hours: s[6][i],
    };
  }
  return { blocks, in_service: inService, summary };
}

/** Dates: "YYYY-MM-DD" strings or Dates (their local date). */
function parseDates(x, arg) {
  const vec = new Vec(x);
  // strings and Dates, mixed as arrays may mix them
  if (!["character", "POSIXct"].includes(vec.type) && !(vec.type === "list" && vec.values.every((v) => typeof v === "string" || v instanceof Date))) {
    throw new TypeError(`'${arg}' must be a vector of character strings or Date objects.`);
  }
  const values = vec.values;
  if (!values.every((v) => v instanceof Date || /^(\d{4})-(\d{2})-(\d{2})$/.test(v))) {
    throw new RangeError(`Invalid date format found in '${arg}'. Please use the strict "'YYYY-MM-DD'" format for all date strings.`);
  }
  return values.map((v) => {
    if (v instanceof Date) {
      if (Number.isNaN(v.getTime())) throw new RangeError(`Could not parse all values in '${arg}'.`);
      return { y: v.getFullYear(), mo: v.getMonth() + 1, d: v.getDate() };
    }
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(v);
    const [y, mo, d] = m.slice(1).map(Number);
    const t = new Date(Date.UTC(y, mo - 1, d));
    if (t.getUTCFullYear() !== y || t.getUTCMonth() !== mo - 1 || t.getUTCDate() !== d) {
      throw new RangeError(`Could not parse all values in '${arg}'. One or more dates are logically invalid (e.g., '2025-02-29').`);
    }
    return { y, mo, d };
  });
}

/**
 * Services active on dates: with
 * no `dates`, `startDate` or `endDate`, the dates with an active service
 * used by some trip are discovered from the network. Columns `date`
 * ("YYYY-MM-DD"), `total_services`, `active_services` and `pct_active`.
 */
export async function checkTransitAvailability(network, options) {
  const opt = optionsObject(options);
  for (const k of Object.keys(opt)) {
    if (!["dates", "startDate", "endDate", "signal"].includes(k)) throw new TypeError(`unknown option '${k}'`);
  }
  assertNetwork(network);
  const has = (k) => opt[k] !== undefined && opt[k] !== null;
  const vector = has("dates") && !has("startDate") && !has("endDate");
  const range = !has("dates") && has("startDate") && has("endDate");
  const discover = !has("dates") && !has("startDate") && !has("endDate");
  if (!discover && !vector && !range) {
    throw new RangeError(
      "Incorrect date arguments provided. Omit all date arguments for discovery, or use one of these methods: Use the 'dates' argument to provide a vector of specific dates. Use both 'startDate' and 'endDate' to provide a continuous date range. You cannot mix these methods or provide an incomplete date range.",
    );
  }
  let days;
  if (discover) {
    const found = await network._one("transit_service_dates", [], opt.signal);
    days = Array.from(found, (v) => ({ y: Math.floor(v / 10000), mo: Math.floor(v / 100) % 100, d: v % 100 }));
  } else if (vector) {
    days = parseDates(opt.dates, "dates");
  } else {
    const start = parseDates(opt.startDate, "startDate");
    const end = parseDates(opt.endDate, "endDate");
    if ([opt.startDate, opt.endDate].some((d) => cm.single(new Vec(d)) !== true)) throw new RangeError("`startDate` and `endDate` must each be a single date.");
    const t0 = Date.UTC(start[0].y, start[0].mo - 1, start[0].d);
    const t1 = Date.UTC(end[0].y, end[0].mo - 1, end[0].d);
    if (t0 > t1) throw new RangeError("`startDate` must be before or the same as `endDate`.");
    days = [];
    for (let t = t0; t <= t1; t += 86400000) {
      const u = new Date(t);
      days.push({ y: u.getUTCFullYear(), mo: u.getUTCMonth() + 1, d: u.getUTCDate() });
    }
  }
  const n = days.length;
  const out = {
    date: days.map((p) => `${pad(p.y, 4)}-${pad(p.mo)}-${pad(p.d)}`),
    total_services: new Int32Array(n),
    active_services: new Int32Array(n),
    pct_active: new Float64Array(n),
  };
  for (let i = 0; i < n; i++) {
    const [total, active] = await network._availability(days[i].y * 10000 + days[i].mo * 100 + days[i].d, opt.signal);
    out.total_services[i] = total;
    out.active_services[i] = active;
    out.pct_active[i] = total === 0 ? 0 : active / total;
  }
  return out;
}

/**
 * The errors the validator gtfs-lib (Conveyal) reports in GTFS feeds. A Network does not keep its feeds, so pass
 * them as buildNetwork() takes them: an array of `{name, data}`, or an
 * object with a `gtfs` array. Columns `file`, `line`, `type`, `field`,
 * `id` and `priority`, feed by feed in the order gtfs-lib finds them.
 * Throws an Error naming the cause for a feed on which gtfs-lib fails
 * instead of listing errors.
 */
export async function getGtfsErrors(feeds) {
  if (feeds instanceof Network) {
    throw new TypeError("a Network does not keep its GTFS feeds: pass them as buildNetwork() takes them ({gtfs: [{name, data}]})");
  }
  const list = Array.isArray(feeds) ? feeds : feeds !== null && typeof feeds === "object" && Array.isArray(feeds.gtfs) ? feeds.gtfs : null;
  if (list === null) fail("feeds", "Must be an array of {name, data} or an object {gtfs}", TypeError);
  await init();
  const cols = [[], [], [], [], [], []];
  list.forEach((f, i) => {
    if (f === null || typeof f !== "object") fail(`gtfs[${i}]`, "Must be an object {name, data}", TypeError);
    assertString(f.name, `gtfs[${i}].name`);
    const r = rawGtfsErrors(f.name, bytesOf(f.data, `gtfs[${i}].data`));
    // a loop, not push(...column): a feed can have more errors than a
    // call can take arguments
    for (let k = 0; k < 6; k++) for (const v of r[k]) cols[k].push(v);
  });
  return {
    file: cols[0],
    line: Int32Array.from(cols[1]),
    type: cols[2],
    field: cols[3],
    id: cols[4],
    priority: cols[5],
  };
}

/**
 * Straight-line distances between two sets of points: every pair at most
 * `maxDistance` metres apart, as columns `from_id`, `to_id` and `distance`.
 */
export function distanceMatrix(origins, destinations, options) {
  const opt = { maxDistance: undefined, ...(options ?? {}) };
  const unknown = Object.keys(opt).filter((k) => k !== "maxDistance" && k !== "onWarning");
  if (unknown.length) throw new RangeError(`distanceMatrix(): unknown option '${unknown[0]}'.`);
  if (opt.maxDistance === undefined) fail("maxDistance", "Must be given (the longest distance kept, in metres)");
  assertNumber(opt.maxDistance, "maxDistance", { lower: 0, finite: true });
  const warn = warner(opt);
  const a = locationPoints(origins, "origins", warn, true);
  const b = locationPoints(destinations, "destinations", warn, true);
  let res;
  try {
    res = rawDistancePairs(Float64Array.from(a.lon), Float64Array.from(a.lat), Float64Array.from(b.lon), Float64Array.from(b.lat), opt.maxDistance);
  } catch (err) {
    throw engineError(err);
  }
  const [from, to, metres] = res;
  return {
    from_id: Array.from(from, (i) => a.ids[i]),
    to_id: Array.from(to, (j) => b.ids[j]),
    distance: metres,
  };
}

/**
 * Share a budget of facilities among groups, from what each further
 * facility adds in each group.
 */
export function allocateBudget(curves, options) {
  const opt = {
    budget: undefined, groups: null, criterion: "utilitarian", weights: null, tiers: null, eligible: null,
    ...(options ?? {}),
  };
  const unknown = Object.keys(opt).filter((k) => !["budget", "groups", "criterion", "weights", "tiers", "eligible"].includes(k));
  if (unknown.length) throw new RangeError(`allocateBudget(): unknown option '${unknown[0]}'.`);
  opt.budget = assertCount(opt.budget, "budget", true);
  assertString(opt.criterion, "criterion");
  if (!["utilitarian", "maximin"].includes(opt.criterion)) {
    fail("criterion", `Must be element of set {'utilitarian','maximin'}, but is '${opt.criterion}'`);
  }
  const columnOf = (table, name, what) => {
    if (table === null || typeof table !== "object") fail(what, "Must be an object of columns or an array of row objects", TypeError);
    const col = column(table, name);
    if (col === undefined || col === null || (Array.isArray(table) && table.length > 0 && Array.from(col).every((v) => v === undefined))) {
      return null;
    }
    return Array.from(col);
  };
  const need = (table, name, what) => {
    const col = columnOf(table, name, what);
    if (col === null) fail(what, `Names must include the element '${name}'`);
    return col;
  };
  const numbers = (col, what) => col.map((v) => {
    if (typeof v !== "number" || Number.isNaN(v)) fail(what, "Must be numbers, with no missing values", TypeError);
    return v;
  });
  const own = need(curves, "group", "curves").map((g) => {
    if (g === null || g === undefined) throw new RangeError("`curves` must not have missing values in 'group'.");
    return String(g);
  });
  const gains = numbers(need(curves, "marginal", "curves"), "curves.marginal");
  sameLengths(curves, ["group", "marginal", "order"], "curves");
  const rank = columnOf(curves, "order", "curves") ?? own.map((_, k) => k);
  let ids;
  let covered;
  let total;
  const known = opt.groups !== null && opt.groups !== undefined;
  if (!known) {
    if (opt.criterion === "maximin") {
      throw new RangeError("Assertion on groups failed: must not be null when criterion is maximin (the demand of each group, for its share covered).");
    }
    ids = [...new Set(own)];
    covered = ids.map(() => 0);
    total = ids.map(() => NaN);
  } else {
    ids = need(opt.groups, "group", "groups").map(String);
    if (new Set(ids).size !== ids.length) throw new RangeError("`groups` must not contain duplicated groups.");
    const has = new Set(ids);
    const absent = [...new Set(own)].filter((g) => !has.has(g));
    if (absent.length) {
      throw new RangeError(`\`curves\` has groups that \`groups\` does not: ${absent.slice(0, 10).map((g) => `"${g}"`).join(", ")}.`);
    }
    total = numbers(need(opt.groups, "total", "groups"), "groups.total");
    const given = columnOf(opt.groups, "covered", "groups");
    covered = given === null ? ids.map(() => 0) : numbers(given, "groups.covered");
  }
  const rule = (name) => {
    const columnName = opt[name];
    if (columnName === null || columnName === undefined) return null;
    assertString(columnName, name);
    if (!known) throw new RangeError(`Assertion on ${name} failed: must be null without \`groups\` (it names a column of \`groups\`).`);
    const col = columnOf(opt.groups, columnName, "groups");
    if (col === null) throw new RangeError(`Assertion on '${name}' failed: \`groups\` has no column "${columnName}".`);
    return col;
  };
  const weight = rule("weights") ?? ids.map(() => 1);
  if (!weight.every((w) => typeof w === "number" && Number.isFinite(w) && w > 0)) {
    fail(`groups.${opt.weights}`, "Must be finite and greater than 0");
  }
  const tier = rule("tiers") ?? ids.map(() => 0);
  if (!tier.every((t) => Number.isInteger(t) && t >= 0 && t < 2 ** 31)) {
    fail(`groups.${opt.tiers}`, "Must be whole numbers from 0");
  }
  const open = rule("eligible") ?? ids.map(() => true);
  if (known) sameLengths(opt.groups, ["group", "total", "covered", opt.weights, opt.tiers, opt.eligible], "groups");
  if (!open.every((e) => typeof e === "boolean")) {
    fail(`groups.${opt.eligible}`, "Must be booleans, with no missing values");
  }
  const index = new Map(ids.map((g, k) => [g, k]));
  const at = own.map((g) => index.get(g));
  const rows = own.map((_, k) => k).sort((a, b) => at[a] - at[b] || rank[a] - rank[b] || a - b);
  const lengths = new Int32Array(ids.length);
  for (const g of at) lengths[g] += 1;
  for (let k = 1; k < rows.length; k++) {
    const [before, now] = [gains[rows[k - 1]], gains[rows[k]]];
    if (at[rows[k]] === at[rows[k - 1]] && now - before > 1e-9 * Math.abs(before)) {
      throw new RangeError(`The gains of a group may not increase: in group "${own[rows[k]]}" a facility adds ${now} after one that adds ${before} (the curves of max_cover solved with swap: false do not increase).`);
    }
  }
  let res;
  try {
    res = rawAllocateBudget(
      Float64Array.from(rows, (k) => gains[k]), lengths, Float64Array.from(covered), Float64Array.from(total),
      Math.round(opt.budget), opt.criterion,
      Float64Array.from(weight), Uint32Array.from(tier), Uint8Array.from(open, (e) => (e ? 1 : 0)),
    );
  } catch (err) {
    throw engineError(err);
  }
  const [group, gain, coveredAfter, lowest, units, priority] = res;
  const gained = ids.map(() => 0);
  group.forEach((g, k) => { gained[g] += gain[k]; });
  return {
    steps: {
      order: Int32Array.from(group, (_, k) => k + 1),
      group: Array.from(group, (g) => ids[g]),
      marginal: gain,
      covered: coveredAfter,
      lowest_share: lowest,
    },
    groups: {
      group: ids,
      units,
      gained: Float64Array.from(gained),
      covered: Float64Array.from(ids, (_, g) => covered[g] + gained[g]),
      share: Float64Array.from(ids, (_, g) => (!known ? NaN : total[g] > 0 ? (covered[g] + gained[g]) / total[g] : 1)),
      priority: Array.from(priority, (k) => (k < 0 ? null : k + 1)),
    },
  };
}
