# Inspecting a network: find_snap(), street_network_bbox(),
# street_network_to_sf(), street_edges(), transit_network_to_sf(),
# check_transit_availability() and get_gtfs_errors().

needs_sf <- function(fun) {
  if (!requireNamespace("sf", quietly = TRUE)) {
    stop("Package 'sf' is needed for ", fun, "(); install it with ",
         "install.packages(\"sf\").", call. = FALSE)
  }
}

#' Find snapped locations of input points on street network
#'
#' Finds where points snap to the street network: snapping is how routing
#' places origins and destinations on the network. The nearest point of a
#' street the mode may use is looked for first within 300 metres of the
#' point and then, if there is none, within `radius`. A point that does not
#' snap is not routed. The street a point snaps to depends on the mode,
#' since some streets cannot be used by some modes (a pedestrian street
#' cannot be used to snap car trips).
#'
#' @param network A network built with [build_network()].
#' @param points Either a `POINT sf` object with an `id` column, in any
#'   coordinate reference system (reprojected to WGS 84, see
#'   [travel_time_matrix()]), or a `data.frame` containing the columns `id`,
#'   `lon` and `lat` (WGS 84).
#' @param radius Numeric. The maximum radius in meters within which to
#'   snap. Defaults to 1600m.
#' @param mode A string. Which mode to consider when trying to snap the
#'   points to the network. Defaults to `WALK`, also allows `BICYCLE` and
#'   `CAR`.
#'
#' @return A table with the original points (`point_id`, `lat`,
#'   `lon`), their snapped coordinates on the street network (`snap_lat`,
#'   `snap_lon`), the distance in meters between the point and its snapped
#'   location (`distance`, haversine on a sphere of radius 6,367,450 m)
#'   and whether the point snapped (`found`). Points that
#'   could not be snapped have `NA` coordinates and distance and
#'   `found = FALSE`.
#'
#'   `r doc_output_class()` A `data.table` result has an index on `found`
#'   (when `options(datatable.auto.index)` is on, as by default).
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' points <- read.csv(file.path(data_path, "spo_points.csv"))
#' snaps <- find_snap(network, points, radius = 2000, mode = "WALK")
#' head(snaps)
find_snap <- function(network,
                      points,
                      radius = 1600,
                      mode = "WALK") {
  kind <- output_class()
  assert_network(network)
  cm_assert(check_numeric(radius, lower = 0, finite = TRUE, max.len = 1), "radius")
  mode_options <- c("WALK", "BICYCLE", "CAR")
  cm_assert_and("mode", check_string(mode), check_names(mode, subset.of = mode_options))

  points <- assign_points_input(points, "points")
  if (length(radius) == 0L) {
    stop("'radius' must be a single number.", call. = FALSE)
  }
  # the check above lets NA through: a logical NA is not a number, a
  # numeric one snaps nothing (a radius of 0)
  if (is.logical(radius)) {
    stop("'radius' must be a number, not NA.", call. = FALSE)
  }
  if (is.na(radius)) radius <- 0
  res <- rs_find_snap(network$ptr, points$lat, points$lon,
                      as.double(radius), mode)
  out <- as_output(new_df(list(
    point_id = points$id,
    lat = points$lat,
    lon = points$lon,
    snap_lat = res$snap_lat,
    snap_lon = res$snap_lon,
    distance = res$distance,
    found = res$found
  )), kind)
  # a data.table result carries an index on `found` (data.table's
  # auto-indexing, when options(datatable.auto.index) is on), so that
  # subsetting by it is fast: the subset below, evaluated where data.table's
  # syntax applies, leaves it
  if (kind == "data.table") {
    eval(call("[", out, quote(found == FALSE), which = TRUE),
         envir = new.env(parent = asNamespace("data.table")))
  }
  out
}

#' Extract the geographic bounding box of the transport network
#'
#' The bounding box of the street network: the envelope of the street
#' layer, which covers every 'OpenStreetMap' node of the ways streets were
#' made from (it can be a little larger than the box of the edges of
#' [street_network_to_sf()]). The ferries of a network built with
#' `road_features = TRUE` are left out of it, and may go beyond it.
#'
#' @inheritParams find_snap
#' @param output A character string specifying the desired output format.
#'   One of `"polygon"` (the default), `"bbox"`, or `"vector"`.
#'
#' @return By default (`output = "polygon"`), an `sfc` with a single
#'   `POLYGON` geometry. If `output = "bbox"`, an `sf` `bbox` object. If
#'   `output = "vector"`, a named numeric vector with `xmin`, `ymin`,
#'   `xmax`, `ymax` coordinates. All outputs are in WGS 84 (EPSG 4326).
#'   Package 'sf' is needed for the first two.
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' street_network_bbox(network, output = "vector")
street_network_bbox <- function(network,
                                output = c("polygon", "bbox", "vector")) {
  assert_network(network)
  output <- match.arg(output)
  coords_vec <- rs_street_bbox(network$ptr)
  names(coords_vec) <- c("xmin", "ymin", "xmax", "ymax")
  if (output == "vector") {
    return(coords_vec)
  }
  needs_sf("street_network_bbox")
  bbox <- sf::st_bbox(coords_vec, crs = 4326)
  if (output == "bbox") {
    return(bbox)
  }
  sf::st_as_sfc(bbox)
}

# A POINT sf of the columns in `df` and coordinate vectors (NA for an empty
# point), built as sfheaders::sf_point() builds one: no "agr" attribute,
# and a bounding box that is NA when any coordinate is (Inf/-Inf for no
# points at all).
point_sf <- function(df, lon, lat) {
  pts <- .mapply(function(x, y) structure(c(x, y), class = c("XY", "POINT", "sfg")),
                 list(lon, lat), NULL)
  geometry <- sf::st_sfc(pts, crs = 4326)
  b <- attr(geometry, "bbox")
  b[] <- if (length(lon) == 0L) {
    c(Inf, Inf, -Inf, -Inf)
  } else {
    suppressWarnings(c(min(lon), min(lat), max(lon), max(lat)))
  }
  attr(geometry, "bbox") <- b
  df$geometry <- geometry
  structure(df, sf_column = "geometry", class = c("sf", "data.frame"))
}

# A LINESTRING sfc from n_points and flat x, y.
linestring_sfc <- function(n_points, x, y) {
  ends <- cumsum(n_points)
  starts <- ends - n_points
  lines <- lapply(seq_along(n_points), function(i) {
    at <- seq.int(starts[i] + 1L, length.out = n_points[i])
    structure(matrix(c(x[at], y[at]), ncol = 2L),
              class = c("XY", "LINESTRING", "sfg"))
  })
  sf::st_sfc(lines, crs = 4326)
}

#' Extract OpenStreetMap network in sf format
#'
#' The street network in `sf` format: the vertices at the ends of street
#' edges and every directed street edge (the connectors of transit stops
#' and park-and-rides left out), in the order of the network's edge index.
#'
#' @inheritParams find_snap
#'
#' @return A list with two `sf` data frames in WGS 84: `vertices`
#'   (`POINT`), with columns `index`, `park_and_ride`, `bike_sharing` and
#'   `geometry`, and `edges` (`LINESTRING`), with columns `edge_index`,
#'   `osm_id`, `from_vertex`, `to_vertex`, `street_class`, `length` (meters),
#'   `walk`, `car`, `car_speed` (km/h), `bicycle`, `bicycle_lts` and
#'   `geometry`. Package 'sf' is needed. With
#'   `options(peabiru.output = "data.table")`, `edges` is an `sf`
#'   `data.table` and `vertices` a plain `sf` data frame (see
#'   [peabiru-package]).
#' @family network functions
#' @export
#' @examplesIf requireNamespace("sf", quietly = TRUE)
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' street_net <- street_network_to_sf(network)
#' head(street_net$edges)
street_network_to_sf <- function(network) {
  kind <- output_class()
  assert_network(network)
  needs_sf("street_network_to_sf")

  v <- rs_street_vertices(network$ptr)
  vertices <- point_sf(new_df(list(
    index = v$index,
    park_and_ride = v$park_and_ride,
    bike_sharing = v$bike_sharing
  )), v$lon, v$lat)

  e <- rs_street_edges(network$ptr)
  edges <- new_df(list(
    edge_index = e$edge_index,
    osm_id = e$osm_id,
    from_vertex = e$from_vertex,
    to_vertex = e$to_vertex,
    street_class = e$street_class,
    length = e$length,
    walk = e$walk,
    car = e$car,
    car_speed = e$car_speed,
    bicycle = e$bicycle,
    bicycle_lts = e$bicycle_lts
  ))
  edges$geometry <- linestring_sfc(e$n_points, e$x, e$y)
  edges <- sf::st_sf(edges)

  list(vertices = as_output_sf(vertices, kind, data_table = FALSE),
       edges = as_output_sf(edges, kind, data_table = TRUE))
}

#' Names and attributes of street edges
#'
#' The name, number, destination, class and length of given edges of the
#' street network, one row each: what a driving instruction says of the
#' streets of an itinerary, whose edges [detailed_itineraries()] and
#' [trip_options()] list with `osm_link_ids = TRUE`.
#'
#' The columns from `name` to `highway`, and `ramp`, come from the tags of
#' the 'OpenStreetMap' ways, which a network keeps only when it is built
#' with `build_network(street_names = TRUE)`. On any other network they are
#' `NA`, and `ramp` is `FALSE`, whatever the street, with a warning; the
#' other columns are the same either way. Printing a network says whether
#' it has street names.
#'
#' The columns from `surface` to `unpaved` are there only on a network built
#' with `build_network(road_features = TRUE)`.
#'
#' An itinerary lists the edges it starts and ends on, which it travels
#' only in part, and of a roundabout the first edge travelled alone, so the
#' lengths given here do not add up to its distance.
#'
#' The ids are those of this network. One built from other data, or a
#' scenario that adds stops to this one ([apply_transit_scenario()]),
#' numbers its edges its own way: give the edges of an itinerary to the
#' network that routed it.
#'
#' @inheritParams find_snap
#' @param edge_ids The edges: whole numbers from 0, as in the column
#'   `edge_index` of [street_network_to_sf()], or one element of the column
#'   `edge_id_list` of an itinerary, a string such as `"[12, 14, 20]"`. An
#'   id that is not an edge of the network is an error.
#'
#' @return A table with one row per id, in the order given (an edge given
#'   twice has two rows), and the columns:
#'
#'   * `edge_id`: the edge, as asked for;
#'   * `osm_id`: the 'OpenStreetMap' way it was made from; negative for the
#'     connectors of transit stops and park-and-rides, which are made from
#'     no way;
#'   * `name`: the name of the street;
#'   * `ref`: the number of the road (`"BR-101"`);
#'   * `destination`: where the edge leads, as signposted: the way's
#'     `destination:forward` or `destination:backward`, whichever is that of
#'     the edge's direction, or its `destination` when cars may take the way
#'     in one direction only, for the edge of that direction. Several places
#'     are separated by semicolons, as they are tagged;
#'   * `destination_ref`: the numbers of the roads the edge leads to
#'     (`destination:ref`, by the same rule);
#'   * `junction_ref`: the number of the exit (`junction:ref`);
#'   * `highway`: the way's `highway` tag (`"trunk"`, `"motorway_link"`,
#'     `"residential"`), finer than `class`;
#'   * `class`: `"MOTORWAY"`, `"PRIMARY"`, `"SECONDARY"`, `"TERTIARY"` or
#'     `"OTHER"`, the `street_class` of [street_network_to_sf()] (ramps and
#'     trunk roads are `"OTHER"`);
#'   * `roundabout`: whether the way is a roundabout;
#'   * `ramp`: whether the way is a ramp (a `highway` that ends in `_link`);
#'   * `length_m`: the length of the edge in metres;
#'   * `surface`, only on a network built with `road_features = TRUE`, as the
#'     three below: what the street is made of, by its `surface` tag (the
#'     worst of several values) or, without one, its `tracktype`: from the best
#'     to the worst `"paved"`, `"rough_paved"`, `"cobble"`, `"compacted"`,
#'     `"gravel"`, `"earth"` or `"soft"`, the names of the `surface_speeds` of
#'     [build_network()]. `NA` where the tags do not say it, and for ferries
#'     and connectors;
#'   * `toll`, `ferry`, `unpaved`: whether the street has a toll, is a ferry
#'     and is unpaved, which the argument `avoid` of [driving_directions()]
#'     goes by. A street is unpaved when its `surface` is `"compacted"` or
#'     worse and also, with a `surface` of `NA`, when it was taken for unpaved
#'     by its class and the streets around it (the section "Tolls, ferries and
#'     unpaved streets" of [build_network()] has the rule).
#'
#'   A text is `NA` where the way does not have the tag.
#'
#'   `r doc_output_class()`
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2, street_names = TRUE)
#' street_edges(network, c(2, 10, 11))
#'
#' @examplesIf requireNamespace("sf", quietly = TRUE)
#' # the streets of a trip by car
#' points <- read.csv(file.path(data_path, "spo_points.csv"))
#' trip <- detailed_itineraries(network, points[1, ], points[5, ],
#'                              mode = "CAR", osm_link_ids = TRUE,
#'                              n_threads = 2)
#' streets <- street_edges(network, trip$edge_id_list[1])
#' streets[c("name", "class", "roundabout", "length_m")]
street_edges <- function(network, edge_ids) {
  kind <- output_class()
  assert_network(network)
  ids <- assign_edge_ids(edge_ids)
  res <- rs_street_edge_attributes(network$ptr, ids)
  if (!rs_network_info(network$ptr)$street_names) {
    warning("The network was built without street names: the columns 'name' to ",
            "'highway' are NA and 'ramp' is FALSE whatever the street. Build it ",
            "with build_network(street_names = TRUE).", call. = FALSE)
  }
  as_output(new_df(res), kind)
}

# The ids of street_edges(): whole numbers, or one text as the column
# `edge_id_list` of an itinerary holds ("[12, 14, 20]", "[]").
assign_edge_ids <- function(edge_ids) {
  if (is.character(edge_ids) && !all(is.na(edge_ids))) {
    cm_assert(check_string(edge_ids), "edge_ids")
    if (!grepl("^\\s*\\[\\s*([0-9]+(\\s*,\\s*[0-9]+)*)?\\s*\\]\\s*$", edge_ids)) {
      fail_assert("edge_ids", paste0(
        "Must be whole numbers, or one string of them as in the column ",
        "'edge_id_list' (\"[12, 14, 20]\"), not \"", edge_ids, "\""
      ))
    }
    edge_ids <- as.numeric(regmatches(edge_ids, gregexpr("[0-9]+", edge_ids))[[1]])
  }
  assert_integerish(edge_ids, "edge_ids", lower = 0)
  as.integer(round(as.numeric(edge_ids)))
}

#' Extract transit network in sf format
#'
#' The public transport network in `sf` format: the stops of the 'GTFS'
#' feeds, and the line of every trip pattern of each route.
#'
#' @inheritParams find_snap
#'
#' @return A list with two `sf` data frames in WGS 84: `stops` (`POINT`),
#'   with columns `stop_index`, `stop_id` (prefixed by the feed id),
#'   `stop_name`, `linked_to_street` and `geometry`, and `routes`
#'   (`LINESTRING`), with columns `agency_id`, `agency_name`, `route_id`,
#'   `long_name`, `short_name`, `mode` and `geometry`. There is one route
#'   row per trip pattern (the trips of a route with the same stops), so
#'   the same route can appear more than once; its line is the GTFS shape
#'   of the first trip of the pattern or, without one, the positions of its
#'   stops. A stop not linked to the street network (outside the area of the
#'   `.pbf`, for instance) has an empty geometry (`POINT EMPTY`), and a
#'   pattern with no line is left out. Positions of stops are those of
#'   their vertices in the street network (the coordinates rounded down to
#'   1e-7 degrees). Package 'sf' is needed. With
#'   `options(peabiru.output = "data.table")`, `routes` is an `sf`
#'   `data.table` and `stops` a plain `sf` data frame (see
#'   [peabiru-package]).
#' @family network functions
#' @export
#' @examplesIf requireNamespace("sf", quietly = TRUE)
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' transit_net <- transit_network_to_sf(network)
#' head(transit_net$stops)
transit_network_to_sf <- function(network) {
  kind <- output_class()
  assert_network(network)
  needs_sf("transit_network_to_sf")

  r <- rs_transit_routes(network$ptr)
  routes <- new_df(list(
    agency_id = r$agency_id,
    agency_name = r$agency_name,
    route_id = r$route_id,
    long_name = r$long_name,
    short_name = r$short_name,
    mode = r$mode
  ))
  routes$geometry <- linestring_sfc(r$n_points, r$x, r$y)
  routes <- sf::st_sf(routes)
  # valid geometries; empty ones (no linked stop) dropped
  if (any(!sf::st_is_valid(routes))) {
    routes <- sf::st_make_valid(routes)
  }
  routes <- routes[!sf::st_is_empty(routes), ]

  s <- rs_transit_stops(network$ptr)
  stops <- point_sf(new_df(list(
    stop_index = s$stop_index,
    stop_id = s$stop_id,
    stop_name = s$stop_name,
    linked_to_street = s$linked_to_street
  )), s$lon, s$lat)

  list(stops = as_output_sf(stops, kind, data_table = FALSE),
       routes = as_output_sf(routes, kind, data_table = TRUE))
}

#' Trip patterns and timetables of the transit network
#'
#' The public transport of a network as tables: its trip patterns, the
#' stops of each, its trips, the periods of its frequency trips and, if
#' asked, the times of every trip at every stop. A *trip pattern* is the trips of one route that call at the same
#' stops in the same order with the same boarding and alighting rules; it
#' is what the routing functions ride, and what a ride of an itinerary
#' names with `ride_details = TRUE` (see [detailed_itineraries()]). The
#' tables are the timetable the network routes on, so they answer
#' questions about the supply (headways, cycle times, which routes serve a
#' stop) without reading the 'GTFS' a second time, and they give the stops
#' a ride passes between boarding and alighting.
#'
#' Trips left out when the network was built (without stop times, or
#' with times that go backwards, for instance) and on-demand trips are not
#' in the tables, and a stop time without a time has the one the routing
#' functions use (interpolated between the timed stops).
#'
#' @section Joining itineraries to the tables:
#' With `ride_details = TRUE`, each ride of [detailed_itineraries()] and of
#' [trip_options()] has `pattern`, `trip_id`, `board_stop_sequence` and
#' `alight_stop_sequence`. The stops of the ride are the rows of
#' `pattern_stops` of that pattern from one sequence to the other, and
#' their times those of `stop_times` for the same `pattern` and `trip_id`:
#'
#' ```r
#' tables <- transit_patterns(network, stop_times = TRUE)
#' rides <- legs[!is.na(legs$pattern), ]
#' stops <- merge(rides, tables$pattern_stops, by = "pattern")
#' stops <- stops[stops$stop_sequence >= stops$board_stop_sequence &
#'                stops$stop_sequence <= stops$alight_stop_sequence, ]
#' stops <- merge(stops, tables$stop_times,
#'                by = c("pattern", "trip_id", "stop_sequence"))
#' ```
#'
#' @inheritParams find_snap
#' @param stop_times A logical. Whether to add the table `stop_times`, one
#'   row per trip and stop (large: on a metropolitan network, millions of
#'   rows). Defaults to `FALSE`.
#'
#' @return A list of tables:
#'   * `patterns`, one row per trip pattern: `pattern` (its number, from 0:
#'     the patterns are numbered as the network holds them, like
#'     `stop_index` in [transit_network_to_sf()]), `route_id` (as in the
#'     feed), `direction_id` (the 'GTFS' `direction_id` of its trips, 0 or
#'     1; `NA` when they have none or do not agree), `mode` (as the rides
#'     of itineraries name it: `"BUS"`, `"RAIL"`, `"SUBWAY"`, ...),
#'     `n_stops`, `n_trips` and `shape_id` (the 'GTFS' shape its rides are
#'     drawn along, `NA` without one);
#'   * `pattern_stops`, one row per stop of each pattern, in order:
#'     `pattern`, `stop_sequence` (the position of the stop in the
#'     pattern, from 1; it is not the `stop_sequence` of the feed, whose
#'     numbers can differ between the trips of a pattern), `stop_id`
#'     (`"<feed>:<stop_id>"`, as in [transit_network_to_sf()] and in the
#'     `board_stop_id` of itineraries), `pickup` and `dropoff` (whether
#'     vehicles can be boarded and left there) and `shape_dist` (metres
#'     from the first stop of the pattern along the line itineraries draw
#'     for its rides, so that the difference between two stops is the
#'     `distance` of a ride between them, before rounding; `NA` for the
#'     stops of a pattern whose line cannot be drawn, such as one without
#'     a shape with a stop that is not linked to the streets);
#'   * `trips`, one row per trip, by pattern and first departure:
#'     `trip_id` (as in the feed; with feeds that share trip ids, a trip is
#'     named by `pattern` and `trip_id` together), `pattern`, `service_id`,
#'     `direction_id`, `first_departure` and `last_arrival` (seconds after
#'     midnight of the service day, above 86400 past midnight) and
#'     `frequency` (`TRUE` for a trip of `frequencies.txt`, whose times are
#'     a template counted from the start of each vehicle);
#'   * `frequencies`, one row per period of each frequency trip (the rows
#'     of `frequencies.txt` the network routes on), in the order of `trips`
#'     and then by start; without rows when the feeds have none:
#'     `trip_id`, `pattern`, `start` and `end` (seconds after midnight: a
#'     vehicle leaves the first stop at `start` and every `headway` after
#'     it, before `end`), `headway` (seconds) and `exact_times` (`TRUE`
#'     when the feed fixes those times, 'GTFS' `exact_times = 1`; `FALSE`
#'     when it only gives the headway);
#'   * `stop_times` (with `stop_times = TRUE`), one row per trip and stop:
#'     `trip_id`, `pattern`, `stop_sequence` (as in `pattern_stops`),
#'     `arrival` and `departure` (seconds, as in `trips`).
#'
#'   A network without public transport gives tables without rows.
#'   `r doc_output_class()`
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' tables <- transit_patterns(network)
#' head(tables$patterns)
#' head(tables$pattern_stops)
#' # trips per route
#' table(tables$patterns$route_id[tables$trips$pattern + 1])
transit_patterns <- function(network, stop_times = FALSE) {
  kind <- output_class()
  assert_network(network)
  assert_flag(stop_times, "stop_times")
  res <- rs_transit_patterns(network$ptr, stop_times)
  out <- lapply(Filter(Negate(is.null), res), new_df)
  as_output_list(out, kind, names(out))
}

#' Check transit service availability by date
#'
#' Counts the public transport services in the GTFS feeds of a network that
#' are active on given dates, and their proportion of all services. Use it
#' to pick a departure
#' date with adequate service: public transport routing only finds trips
#' on dates when services run (per the GTFS calendars and date
#' exceptions).
#'
#' When no date arguments are supplied, the function discovers all dates
#' with an active service referenced by a retained transit trip, including
#' frequency-based trips. This accounts for weekday calendars and date
#' exceptions, including exception-only services. A date with active
#' service does not guarantee a trip at every departure time or between
#' every pair of points.
#'
#' You can also specify the dates to check in two ways: a vector of
#' specific dates in `dates`, or a continuous range with `start_date` and
#' `end_date`. You cannot combine these methods. In all modes,
#' `total_services` counts every imported service, not only those used by
#' trips; counts are of services, not trips. If calendar bounds are
#' invalid, automatic discovery fails naming the service; explicit date
#' queries remain available.
#'
#' @inheritParams find_snap
#' @param dates A vector of specific dates to be checked. Can be character
#'   strings in "YYYY-MM-DD" format, or objects of class `Date`. This
#'   argument cannot be used with `start_date` or `end_date`. Defaults to
#'   `NULL`; when all date arguments are `NULL`, operating dates are
#'   discovered from the network.
#' @param start_date The start date for a continuous date range. Must be a
#'   single character string in "YYYY-MM-DD" format or a `Date` object. Must
#'   be used with `end_date`.
#' @param end_date The end date for a continuous date range. Must be a
#'   single character string in "YYYY-MM-DD" format or a `Date` object. Must
#'   be used with `start_date`.
#'
#' @return A table with four columns: `date` (`Date`),
#'   `total_services`, `active_services` and `pct_active` (the proportion
#'   of active services). Automatic discovery returns dates in ascending
#'   order, or a zero-row table with these columns if no retained transit
#'   trips operate.
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' head(check_transit_availability(network))
#' check_transit_availability(network, dates = c("2019-05-13", "2019-05-19"))
check_transit_availability <- function(network,
                                       dates = NULL,
                                       start_date = NULL,
                                       end_date = NULL) {
  kind <- output_class()
  assert_network(network)

  is_valid_dates_vector <- !is.null(dates) && is.null(start_date) && is.null(end_date)
  is_valid_date_range <- is.null(dates) && !is.null(start_date) && !is.null(end_date)
  discover_dates <- is.null(dates) && is.null(start_date) && is.null(end_date)
  if (!discover_dates && !is_valid_dates_vector && !is_valid_date_range) {
    cli_abort_text("Incorrect date arguments provided.", c(
      i = "Omit all date arguments for discovery, or use one of these methods:",
      "*" = "Use the `dates` argument to provide a vector of specific dates.",
      "*" = "Use both `start_date` and `end_date` to provide a continuous date range.",
      x = "You cannot mix these methods or provide an incomplete date range."
    ))
  }

  parse_date_input <- function(date_input, arg_name) {
    if (inherits(date_input, "Date")) {
      return(date_input)
    }
    if (!is.character(date_input)) {
      cli_abort_text(paste0("`", arg_name,
                            "` must be a vector of character strings or Date objects."))
    }
    if (any(!grepl("^\\d{4}-\\d{2}-\\d{2}$", date_input))) {
      cli_abort_text(bullets = c(
        x = paste0("Invalid date format found in `", arg_name, "`."),
        i = "Please use the strict \"'YYYY-MM-DD'\" format for all date strings."
      ))
    }
    parsed <- lapply(date_input, function(d) {
      tryCatch(as.Date(d), error = function(e) as.Date(NA))
    })
    parsed <- as.Date(do.call("c", parsed))
    if (anyNA(parsed)) {
      cli_abort_text(bullets = c(
        x = paste0("Could not parse all values in `", arg_name, "`."),
        i = "One or more dates are logically invalid (e.g., '2025-02-29')."
      ))
    }
    parsed
  }

  if (discover_dates) {
    found <- rs_transit_service_dates(network$ptr)
    dates_formatted <- sprintf("%04d-%02d-%02d", found %/% 10000L,
                               (found %/% 100L) %% 100L, found %% 100L)
    if (length(found) == 0L) dates_formatted <- character(0)
  } else if (!is.null(dates)) {
    dates_formatted <- format(parse_date_input(dates, "dates"), "%Y-%m-%d")
  } else {
    start_d <- parse_date_input(start_date, "start_date")
    end_d <- parse_date_input(end_date, "end_date")
    if (length(start_d) > 1 || length(end_d) > 1) {
      cli_abort_text("`start_date` and `end_date` must each be a single date.")
    }
    if (start_d > end_d) {
      cli_abort_text("`start_date` must be before or the same as `end_date`.")
    }
    dates_formatted <- format(seq(from = start_d, to = end_d, by = "day"), "%Y-%m-%d")
  }

  yyyymmdd <- as.integer(gsub("-", "", dates_formatted, fixed = TRUE))
  counts <- vapply(yyyymmdd, function(d) rs_transit_availability(network$ptr, d),
                   numeric(2))
  dim(counts) <- c(2L, length(yyyymmdd))
  total <- as.integer(counts[1, ])
  active <- as.integer(counts[2, ])
  as_output(new_df(list(
    date = as.Date(dates_formatted),
    total_services = total,
    active_services = active,
    # as.numeric: ifelse() of no dates is logical(0), the column double
    pct_active = as.numeric(ifelse(total == 0L, 0, active / total))
  )), kind)
}

#' Get GTFS errors encountered in network building
#'
#' The errors found in the network's 'GTFS' feeds, as the validator
#' 'gtfs-lib' (Conveyal) reports them. [build_network()] refuses to build a
#' network when any error has priority `"HIGH"`; this lists them, also for
#' a directory a network could not be built from.
#'
#' The feeds are read again (the files the network was built from, or the
#' `.zip` files of the directory given) with gtfs-lib's checks:
#' every check of its table loaders (empty required fields, numbers, times
#' and URLs that do not parse, values out of range, duplicate and missing
#' keys, references to stops, trips, routes, services, agencies and fares
#' that do not exist, tables missing, empty or in a subfolder of the
#' `.zip`) and of its post-load validation (services, parent stations,
#' stops in places with nearly no population, GTFS-Flex trips), with the
#' `file`, `line`, `type`, `field`, `id` and `priority` gtfs-lib gives. The
#' rows are listed feed by feed, in the order gtfs-lib finds them. A feed on
#' which gtfs-lib fails instead of listing errors (a date that is not
#' `YYYYMMDD`, a frequency of a trip that does not exist, a service or fare
#' without an id) is an error naming the cause, as is a `locations.geojson`
#' (of GTFS-Flex zones) that is not in UTF-8. GTFS-Flex zones and location
#' groups are read as gtfs-lib reads them, for its errors; on-demand trips
#' are not routed.
#'
#' Nothing is written to the data folder. The types of the columns are
#' those `data.table::fread()` would give a file of these rows: a column
#' with no value at all (often `field` or `id`) is logical, `line` is an
#' integer.
#'
#' @param network A network built with [build_network()], or the path
#'   of a directory with 'GTFS' feeds (`.zip`), for instance one a network
#'   could not be built from.
#'
#' @return A table with columns `file` (the table, without
#'   `.txt`), `line` (the record, the header being line 1; 0 for a whole
#'   table), `type` (gtfs-lib's error class), `field`, `id` (the key
#'   concerned, for duplicate keys and suspect stop locations) and
#'   `priority` (`"HIGH"`, `"MEDIUM"`, `"LOW"` or `"UNKNOWN"`).
#'
#'   `r doc_output_class()`
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' get_gtfs_errors(network)
get_gtfs_errors <- function(network) {
  kind <- output_class()
  if (inherits(network, "peabiru_network")) {
    assert_network(network)
    paths <- rs_feed_paths(network$ptr)
  } else if (is.character(network)) {
    assert_string(network, "network")
    if (!dir.exists(network)) {
      stop("Directory '", network, "' does not exist.", call. = FALSE)
    }
    paths <- rs_gtfs_files(normalizePath(path.expand(network)))
  } else {
    stop("Assertion on 'network' failed: Must inherit from class ",
         "'peabiru_network'/'character', but has class '",
         paste(class(network), collapse = "/"), "'.", call. = FALSE)
  }
  errors <- rs_gtfs_errors(paths)
  as_output(as_read_by_fread(errors), kind)
}

# The table as data.table::fwrite() to a file and data.table::fread() of
# that file make it: fread() guesses the type of each column
# (all empty: logical; "" for an NA string; numbers as numbers).
as_read_by_fread <- function(cols) {
  if (requireNamespace("data.table", quietly = TRUE)) {
    f <- tempfile(fileext = ".csv")
    on.exit(unlink(f), add = TRUE)
    data.table::fwrite(new_df(cols), f)
    return(as.data.frame(data.table::fread(f, header = TRUE)))
  }
  # without data.table, the same guesses for the values gtfs-lib writes
  guess <- function(x) {
    x[is.na(x)] <- ""
    if (all(x == "")) return(rep(NA, length(x)))
    if (all(x == "" | grepl("^[-+]?[0-9]+$", x))) {
      v <- suppressWarnings(as.numeric(x))
      if (all(is.na(v) | abs(v) <= .Machine$integer.max)) return(as.integer(v))
      return(v)
    }
    if (all(x == "" | !is.na(suppressWarnings(as.numeric(x))))) {
      return(suppressWarnings(as.numeric(x)))
    }
    x
  }
  out <- lapply(cols, function(x) guess(as.character(x)))
  out$line <- if (length(cols$line)) as.integer(cols$line) else logical(0)
  new_df(out)
}
