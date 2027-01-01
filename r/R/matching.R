#' Match lines and GPS traces to the streets
#'
#' Map matching: the streets that lines, or the points of GPS traces, follow
#' by car. The result is the route along the streets with every street edge
#' driven, the place of each point on them, or the directions a driver would
#' have been given.
#'
#' Of all the ways to drive by the points of a trace, the most likely is
#' taken, by the hidden Markov model of Newson and Krumm (2009): a point may
#' be on any street open to cars within `radius` metres, the nearer the
#' likelier, and from one point to the next the car takes the fastest way,
#' with the turn costs and the turn restrictions of the network, the likelier
#' the closer its length is to the straight line between the two. Points may
#' be a few metres or some kilometres apart, but between points far apart the
#' fastest way is all there is to go by.
#'
#' @section `radius` and `gps_accuracy`:
#' `gps_accuracy` says how far the points are from where the car was: it is
#' their standard deviation in metres. The default, 10, is for the points of a
#' phone. For a line drawn along the streets, such as that of an itinerary, 5
#' or less also gives back loops and side streets of a few tens of metres,
#' which 10 may take for errors of the points. Points closer to each other than
#' twice this say nothing of where the car goes and are placed on the way found
#' by the others, even where that is farther than `radius` from them.
#'
#' `radius` is how far from a point its street may be, at most. Keep it at
#' four times `gps_accuracy` or more: with less, points that are on a street
#' are left out and the trace breaks into pieces. For noisy points raise
#' both, as in `gps_accuracy = 20, radius = 100`; a larger radius takes
#' longer.
#'
#' @section Gaps:
#' A trace comes in stretches: along the streets, or gaps, where it keeps the
#' line it came with. A stretch starts at the place of its first point and ends
#' at that of its last: points that noise puts before the one or after the
#' other are held there, and its distance is the one from place to place. There
#' is a gap at the points with no street near enough, between two points with
#' no way from one to the other, or only one much longer than the straight line
#' (more than 100 m plus five times the larger of it and the usual distance
#' from one point of the trace to the next) or than 200 km, and where the
#' points cross a street without following it. Of the places where the next
#' point may be, those that the car reaches later than the first of them, by
#' more than half its time and 3 minutes, are not taken. A gap is never an
#' error; a trace with no stretch along the streets gives a warning.
#'
#' @section What is not done:
#' * Times of the points are not read, nor heights: durations are those of
#'   the network, as in a car itinerary along the same way.
#' * Only the car is supported: any other `mode` is an error.
#' * A KMZ file has to be unzipped first.
#' * A car that turns round and goes back by less than five times
#'   `gps_accuracy` is taken for an error of the points.
#' * Which of two streets drawn one on the other was driven cannot be told.
#'
#' @section The format of 'OSRM':
#' With `format = "osrm"` each trace has one text, JSON in the shape of the
#' answer of the match service of 'OSRM' (<https://project-osrm.org>), for
#' the programs that read those. `matchings` has a route per stretch along
#' the streets, with one leg whose steps are the maneuvers, as
#' [driving_directions()] writes them. `tracepoints` has one element per
#' point, `null` for those of a gap: the `name` and `location` of its place
#' on the street, the `distance` to it, `matchings_index`, from 0, and
#' `waypoint_index`, 0 for the first point of the stretch, 1 for the last and
#' `null` for those between. A trace on no street has
#' `{"code":"NoMatch","message":"Could not match the trace."}`. There is no
#' `confidence`, `alternatives_count` nor `hint`.
#'
#' @inheritParams travel_time_matrix
#' @param network A network built with [build_network()]; for
#'   `output = "directions"`, with `street_names = TRUE`.
#' @param trace The traces, one or more:
#'   * a string, the path of a file, as [read_trace()] reads it: `.gpx`,
#'     `.kml`, `.geojson`, `.json` or `.csv`;
#'   * a data frame of points with columns `lon` and `lat` (WGS 84) and, for
#'     more than one trace, `trace_id`. The order of the rows is the order
#'     the points were passed by, and traces come in the order they first
#'     appear. Without `trace_id` all are one trace, `"1"`. An id is text or a
#'     number: a missing one (`NA`, `NaN` or blank) is an error, and so is a
#'     double of 2^53 or more, which may not be the number that was written
#'     (the `integer64` of 'bit64' are exact);
#'   * an `sf` or `sfc` of `LINESTRING`s or `MULTILINESTRING`s, each line a
#'     trace. The id of a feature is the first it has of the columns
#'     `trace_id`, `id` and `name`, when no other feature has it, and else
#'     its number; the second line of the same feature has `/2` after it.
#' @param mode A string. What went along the traces: only `"CAR"` (the
#'   default) is supported.
#' @param radius A number. Metres between a point and the streets it may be
#'   on, at most. More than 0, up to 1000; defaults to 50.
#' @param gps_accuracy A number. How far the points are from where the car
#'   was, metres (their standard deviation). From 0.01 to 1000; defaults to
#'   10.
#' @param output A string, what to return: `"route"` (the default), one row
#'   per stretch; `"points"`, one row per point; or `"directions"`, one row
#'   per maneuver.
#' @param format A string: `"table"` (the default) or, with
#'   `output = "directions"` only, `"osrm"`, one JSON text per trace (see
#'   "The format of 'OSRM'").
#' @param geometry A string, for `format = "osrm"` only: how the lines are
#'   written, `"polyline6"` (what `NULL`, the default, stands for) or
#'   `"polyline"`, encoded with 6 or 5 decimal places, or `"geojson"`.
#' @param driving_side A string, for `format = "osrm"` only: `"right"` (what
#'   `NULL`, the default, stands for) or `"left"`, the side of the road the
#'   steps report. It changes no maneuver.
#' @param drop_geometry A logical. Whether to leave the lines out and return
#'   a table without geometry. It must be `FALSE` with `format = "osrm"`,
#'   which needs the lines; `output = "points"` has no lines either way.
#'
#' @return A table with the columns below, `trace_id` (text) the first. For
#'   `"route"` and `"directions"`, an `sf` of `LINESTRING`s in EPSG:4326
#'   unless `drop_geometry = TRUE`.
#'
#'   With `output = "route"`, one row per stretch, in order:
#'
#'   * `stretch`: its number in the trace, from 1;
#'   * `matched`: whether it is along the streets, `FALSE` for a gap;
#'   * `first_point`, `last_point`: the points of the trace at its ends, by
#'     their numbers, from 1. A gap runs from the last point of the stretch
#'     before it to the first of the one after it;
#'   * `distance`: metres, driven or, for a gap, of its line;
#'   * `duration`: seconds of the drive; `NA` for a gap;
#'   * `edge_ids`: the street edges driven, in order, a string such as
#'     `"[12, 14, 20]"` that [street_edges()] takes; `"[]"` for a gap. An
#'     edge driven twice is there twice;
#'   * `geometry`: the line driven or, for a gap, that of the trace.
#'
#'   With `output = "points"`, one row per point, a table without geometry:
#'
#'   * `point`: its number in the trace, from 1, and `lon`, `lat`, as given;
#'   * `matched`: whether it is on a stretch along the streets. The columns
#'     after `stretch` are `NA` when it is not;
#'   * `stretch`: the stretch it is on;
#'   * `edge_id`, `osm_id`: the street edge and the 'OpenStreetMap' way it is
#'     part of;
#'   * `offset`: metres along the edge from its start;
#'   * `distance`: metres between the point and its place on the street;
#'   * `matched_lon`, `matched_lat`: that place.
#'
#'   With `output = "directions"`, one row per maneuver of each stretch along
#'   the streets: `stretch` and the columns of [driving_directions()] from
#'   `step` on, those of tolls, ferries and unpaved streets included on a
#'   network built with `road_features = TRUE` (`not_avoided` is always `""`:
#'   the way is that of the trace). With `format = "osrm"`, one row per trace: `trace_id` and
#'   `osrm`, the JSON text.
#'
#'   `r doc_output_class(sf = TRUE)` With "data.table", all are
#'   `data.table`s.
#' @references Newson, P. and Krumm, J. (2009). Hidden Markov map matching
#'   through noise and sparseness. *Proceedings of the 17th ACM SIGSPATIAL
#'   International Conference on Advances in Geographic Information Systems*,
#'   336-343. \doi{10.1145/1653771.1653818}
#' @seealso [read_trace()] for the points of a file; [street_edges()] for
#'   the names of the streets of `edge_ids`.
#' @family routing functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2, street_names = TRUE)
#'
#' # the points of a drive, some metres off the streets
#' ride <- data.frame(
#'   lon = c(-46.6295, -46.6290, -46.6291, -46.6309, -46.6330, -46.6351,
#'           -46.6368, -46.6387, -46.6407, -46.6426, -46.6445, -46.6454,
#'           -46.6434, -46.6434, -46.6416, -46.6409),
#'   lat = c(-23.5560, -23.5547, -23.5559, -23.5563, -23.5564, -23.5564,
#'           -23.5562, -23.5559, -23.5555, -23.5552, -23.5544, -23.5530,
#'           -23.5527, -23.5511, -23.5503, -23.5499)
#' )
#' route <- match_trace(network, ride, drop_geometry = TRUE, n_threads = 2)
#' route[, c("matched", "first_point", "last_point", "distance", "duration")]
#'
#' # the streets driven
#' unique(street_edges(network, route$edge_ids[1])$name)
#'
#' # where each point was
#' points <- match_trace(network, ride, output = "points", n_threads = 2)
#' points[1:3, c("point", "edge_id", "distance", "matched_lon", "matched_lat")]
#'
#' # what a driver would have been told
#' steps <- match_trace(network, ride, output = "directions",
#'                      drop_geometry = TRUE, n_threads = 2)
#' steps[, c("type", "modifier", "name", "distance")]
match_trace <- function(network,
                        trace,
                        mode = "CAR",
                        radius = 50,
                        gps_accuracy = 10,
                        output = "route",
                        format = "table",
                        geometry = NULL,
                        driving_side = NULL,
                        drop_geometry = FALSE,
                        new_carspeeds = NULL,
                        carspeed_scale = 1,
                        n_threads = Inf,
                        verbose = FALSE,
                        progress = TRUE) {
  kind <- output_class()
  assert_network(network)
  assert_string(mode, "mode")
  if (toupper(mode) != "CAR") {
    unsupported(paste0("mode \"", mode, "\" in match_trace()"),
                ": traces are matched to the streets of cars (\"CAR\")")
  }
  assert_number(radius, "radius", lower = 0, upper = 1000)
  if (radius == 0) fail_assert("radius", "Element 1 is not > 0")
  assert_number(gps_accuracy, "gps_accuracy", lower = 0.01, upper = 1000)
  assert_one_of(output, "output", c("route", "points", "directions"))
  assert_flag(drop_geometry, "drop_geometry")
  osrm <- assign_osrm(format, geometry, driving_side, drop_geometry)
  if (!is.null(osrm) && output != "directions") {
    stop("format = \"osrm\" gives the directions: it goes with ",
         "output = \"directions\", not \"", output, "\".", call. = FALSE)
  }
  threads <- assign_n_threads(n_threads)
  check_messages(verbose, progress)
  if (output == "directions" && !rs_network_info(network$ptr)$street_names) {
    stop("match_trace() with output = \"directions\" needs the names of the ",
         "streets, and the network was built without them. Build it with ",
         "build_network(street_names = TRUE).", call. = FALSE)
  }
  lines <- is.null(osrm) && output != "points" && !drop_geometry
  if (lines && !requireNamespace("sf", quietly = TRUE)) {
    stop("Package 'sf' is needed for the geometry of matched traces; ",
         "install it or use 'drop_geometry = TRUE'.", call. = FALSE)
  }
  scenario <- scenario_spec(new_carspeeds, carspeed_scale, NULL, network)
  trace <- assign_trace(trace)

  res <- raise_if_stopped(rs_match_trace(
    network$ptr, trace$ids, trace$n_points, trace$lat, trace$lon,
    as.double(radius), as.double(gps_accuracy), output, threads,
    drop_geometry, scenario, osrm
  ))
  if (length(res$lost) > 0) {
    warning(length(res$lost), " trace(s) follow no street that a car may use: ",
            paste0("\"", res$lost, "\"", collapse = ", "), ".", call. = FALSE)
  }
  if (!is.null(osrm)) {
    return(as_output(new_df(list(trace_id = trace$ids, osrm = res$osrm)), kind))
  }
  columns <- setdiff(names(res), c("lost", "trace", "n_points", "x", "y"))
  out <- new_df(c(list(trace_id = trace$ids[res$trace]), res[columns]))
  if (!lines) return(as_output(out, kind))
  out$geometry <- if (nrow(out) > 0) {
    linestring_sfc(res$n_points, res$x, res$y)
  } else {
    sf::st_sfc(sf::st_linestring(), crs = 4326)[0]
  }
  as_output_sf(sf::st_sf(out, crs = 4326), kind, data_table = TRUE)
}

#' Read the points of GPS traces from a file
#'
#' The points of the tracks, routes or lines of a file as a table, to look
#' at, to filter or to change before [match_trace()], which takes it (and
#' the path of the file as well).
#'
#' The traces of a file are:
#'
#' * `.gpx`: each segment of each track and each route. Waypoints alone are
#'   not, and what is inside `extensions` is not read;
#' * `.kml`: each line, those of a `MultiGeometry` one each, and each
#'   `gx:Track`. A `.kmz` is a zipped `.kml` and has to be unzipped first;
#' * `.geojson`, `.json`: each line, in WGS 84 or in the system that the `crs`
#'   of the file names, which is converted: SIRGAS 2000, SAD69, Corrego Alegre
#'   1970-72, the UTM zones of these and of WGS 84, Brazil Polyconic and
#'   Pseudo-Mercator (x first, then y). Any other `crs`, or one that is a link,
#'   is an error. Other geometries are left out, with a warning;
#' * `.csv`: the rows with columns `lon` and `lat`, by `trace_id` when there
#'   is such a column, whose text is the id. Every row has as many fields as
#'   the header, with commas between them: a decimal comma is an error. Files
#'   that `write.csv()` and `write.table(sep = ",")` of R write with the names
#'   of the rows are read too.
#'
#' The id of a trace is the name of its track, route or placemark, or the
#' first that the feature of a GeoJSON file has of `trace_id` and `id` in its
#' properties, its own `id`, and `name`, when no other of the file has it, and
#' else its number in the file, from 1; the second trace of the same one has
#' `/2` after it. Times and heights are not read.
#'
#' @param path A string. The path of a `.gpx`, `.kml`, `.geojson`, `.json` or
#'   `.csv` file.
#'
#' @return A table with one row per point, in the order of the file:
#'   `trace_id` (text), `point` (its number in the trace, from 1), `lon` and
#'   `lat` (degrees).
#'
#'   `r doc_output_class()`
#' @seealso [match_trace()]
#' @export
#' @examples
#' file <- tempfile(fileext = ".gpx")
#' writeLines(c(
#'   "<gpx><trk><name>ride</name><trkseg>",
#'   "<trkpt lat=\"-23.5560\" lon=\"-46.6296\"/>",
#'   "<trkpt lat=\"-23.5559\" lon=\"-46.6330\"/>",
#'   "</trkseg></trk></gpx>"
#' ), file)
#' read_trace(file)
read_trace <- function(path) {
  kind <- output_class()
  trace <- trace_from_file(path, "path")
  as_output(new_df(list(
    trace_id = rep(trace$ids, trace$n_points),
    point = sequence(trace$n_points),
    lon = trace$lon,
    lat = trace$lat
  )), kind)
}

# The traces of match_trace(): list(ids, n_points, lon, lat), the first two
# one per trace, the others the points of all of them, one after the other.
assign_trace <- function(trace) {
  if (is.character(trace)) return(trace_from_file(trace, "trace"))
  if (inherits(trace, c("sf", "sfc"))) return(trace_from_lines(trace, "trace"))
  if (is.data.frame(trace)) return(trace_from_table(trace, "trace"))
  stop("'trace' must be the path of a file, a 'data.frame' of points with ",
       "'lon' and 'lat', or an 'sf' of lines.", call. = FALSE)
}

trace_from_file <- function(path, name) {
  assert_string(path, name)
  extension <- tolower(sub("^.*\\.", "", basename(path)))
  if (!extension %in% c("gpx", "kml", "kmz", "geojson", "json", "csv")) {
    stop("'", name, "' must be a .gpx, .kml, .geojson, .json or .csv file, not \"",
         path, "\".", call. = FALSE)
  }
  # the core reads these, and says what a KMZ is
  traces <- rs_read_traces(enc2utf8(path.expand(path)))
  if (length(traces$note) > 0) warning(traces$note, call. = FALSE)
  traces
}

# The points of a table, by `trace_id` in the order these first appear.
trace_from_table <- function(x, name) {
  x <- as.data.frame(x)
  cm_assert(check_names(names(x), must.include = c("lon", "lat")), name)
  cm_assert(check_numeric(x$lon), paste0(name, "$lon"))
  cm_assert(check_numeric(x$lat), paste0(name, "$lat"))
  if (nrow(x) == 0) stop("'", name, "' has no points.", call. = FALSE)
  lon <- as.double(x$lon)
  lat <- as.double(x$lat)
  missing <- which(is.na(lon) | is.na(lat))
  if (length(missing) > 0) {
    stop("A coordinate is missing in row ", missing[1], " of '", name,
         "': leave the point out.", call. = FALSE)
  }
  if (!"trace_id" %in% names(x)) {
    return(list(ids = "1", n_points = length(lon), lon = lon, lat = lat))
  }
  id <- id_text(x[["trace_id"]], name)
  missing <- which(is.na(id))
  if (length(missing) > 0) {
    stop("The trace_id is missing in row ", missing[1], " of '", name, "'.",
         call. = FALSE)
  }
  ids <- unique(id)
  at <- match(id, ids)
  rows <- order(at)
  list(ids = ids, n_points = tabulate(at, length(ids)), lon = lon[rows], lat = lat[rows])
}

# The lines of an sf or sfc, each a trace; other geometries are left out.
trace_from_lines <- function(x, name) {
  if (!requireNamespace("sf", quietly = TRUE)) {
    stop("Package 'sf' is needed to use an sf object as '", name, "'.", call. = FALSE)
  }
  x <- as_wgs84(x, name)
  geometry <- unclass(sf::st_geometry(x))
  others <- 0L
  lines_of <- function(g) {
    if (inherits(g, "LINESTRING")) return(list(unclass(g)))
    if (inherits(g, "MULTILINESTRING")) return(unclass(g))
    if (inherits(g, "GEOMETRYCOLLECTION") && length(g) > 0) {
      return(do.call(c, lapply(unclass(g), lines_of)))
    }
    others <<- others + 1L
    NULL
  }
  lines <- lapply(geometry, lines_of)
  with_lines <- which(lengths(lines) > 0)
  lines <- lapply(lines[with_lines], function(of) of[vapply(of, NROW, 0L) > 0])
  if (sum(lengths(lines)) == 0) {
    stop("'", name, "' has no lines (LINESTRING, MULTILINESTRING)",
         if (others > 0) ": give points as a 'data.frame' with 'lon' and 'lat'",
         ".", call. = FALSE)
  }
  if (others > 0) {
    warning(others, " geometry(ies) of '", name, "' other than lines are left out.",
            call. = FALSE)
  }
  names <- rep(NA_character_, length(with_lines))
  for (column in intersect(c("trace_id", "id", "name"), names(x))) {
    if (inherits(x, "sf") && column != attr(x, "sf_column")) {
      none <- which(is.na(names))
      names[none] <- id_text(x[[column]], name, with_lines[none])
    }
  }
  ids <- rs_trace_ids(enc2utf8(names), lengths(lines))
  lines <- do.call(c, lines)
  xy <- do.call(rbind, lapply(lines, function(line) line[, 1:2, drop = FALSE]))
  list(ids = ids, n_points = vapply(lines, NROW, 0L),
       lon = as.double(xy[, 1]), lat = as.double(xy[, 2]))
}

# The ids of these rows of a column of `name` as text, `NA` for a blank one and
# for NaN; whole numbers without an exponent. A double of 2^53 or more may not be
# the number that was written, and two ids may be one: an error.
id_text <- function(x, name, rows = seq_along(x)) {
  if (inherits(x, "integer64")) {
    # of 'bit64': the integers are the bits of the doubles, and without the
    # package loaded R takes them for these
    return(rs_integer64_text(as.double(unclass(x))[rows]))
  }
  x <- x[rows]
  text <- as.character(x)
  if (is.numeric(x)) {
    x <- as.double(x)
    large <- which(abs(x) >= 2^53)
    if (length(large) > 0) {
      stop("An id of '", name, "' is the number ", sprintf("%.0f", x[large[1]]),
           ", too large to be exact (2^53 or more): give it as text.", call. = FALSE)
    }
    whole <- which(x == trunc(x))
    text[whole] <- sprintf("%.0f", x[whole] + 0)
    text[is.na(x)] <- NA
  }
  text[!is.na(text) & !nzchar(trimws(text))] <- NA
  enc2utf8(text)
}
