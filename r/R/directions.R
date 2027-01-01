#' Driving directions between origin-destination pairs
#'
#' What a driver is told along the fastest car trip of each pair: one row
#' per maneuver (depart, turn, take a ramp, leave a roundabout by its
#' second exit, arrive), with the street that follows, the metres and
#' seconds to the next maneuver, and the line between the two. It needs a
#' network built with `build_network(street_names = TRUE)`; any other is an
#' error.
#'
#' The way is the fastest one. Each point meets the nearest street that a car
#' may use, one-way streets included but not motorways, tunnels and covered
#' ways, and the car leaves a one-way street, or arrives by it, in its
#' direction. An origin whose nearest place on a street is a junction is at the
#' junction: the car leaves by any of the streets there, whichever serves the
#' trip best. When no trip gets to the one-way street of a destination within
#' the time limits, the destination meets the nearest street with two ways
#' instead. [detailed_itineraries()] and the travel time matrices leave the
#' one-way streets out: their points meet the nearest street with two ways.
#' Where both points of a pair meet the same streets by either rule, and the
#' origin is not at a junction, the way is that of [detailed_itineraries()]
#' with `mode = "CAR"` and the same arguments; near one-way streets the two
#' trips can start and end on other streets and take other times, and from a
#' junction the itinerary, which leaves it along the street that the point
#' meets, can take longer.
#'
#' The distances, the durations and the lines are of what is driven: the
#' metres and the seconds along the streets, from the place where the origin
#' meets its street to the one where the destination meets its own. The way
#' between each point and its street is in none of them, so that from a point
#' to itself there are 0 m and 0 s. [detailed_itineraries()] and
#' [travel_time_matrix()] do count it, on foot at their `walk_speed`, so their
#' times are longer for points away from a street. An itinerary also has its
#' metres in the distance, and the whole of its first and last street segments
#' in its distance and line.
#'
#' The limits `max_trip_duration` and `max_car_time` are of the time driven too:
#' a pair has rows when their durations add up to the limit or less. In
#' [detailed_itineraries()] and the travel time matrices the same arguments are
#' of the time from point to point, the way to the streets included, so a pair
#' may have directions and no itinerary within the same limit.
#'
#' A junction gets a maneuver when there is something to say: not at a bend
#' where no other street meets, nor where the way goes on as anyone would
#' expect, as along a road that a ramp leaves. Where other streets meet and
#' a car may take none of them, only a turn of more than 40 degrees is told.
#' The ramps are those of motorways and trunk roads (`motorway_link`,
#' `trunk_link`); the links of lesser roads are streets like others.
#' Junctions a few metres apart that a driver takes for one (a slip lane,
#' the two carriageways of a divided road, two side streets not quite in
#' front of each other) get one maneuver or none. A street that changes
#' name with no turn is told when the new one is followed for 200 m or
#' more, and not when the road keeps its number. Nothing is told at a
#' junction less than 1 m from where the drive starts or ends.
#'
#' No text is given: `type` and `modifier` are words of a fixed list, those
#' of the route steps of 'OSRM' (<https://project-osrm.org>), to write the
#' instructions from, in any language.
#'
#' @section Avoiding tolls, ferries and unpaved streets:
#' On a network built with `build_network(road_features = TRUE)`, `avoid` keeps
#' the trips off any of `"toll"`, `"ferry"` and `"unpaved"`. It is a ban, however
#' much longer the way is, with three exceptions:
#'
#' * the streets that the two points are on may have any of them (an origin at
#'   a junction starts along one to avoid only when no other way leads from
#'   there to the rest of the streets);
#' * a point may have nothing else around it, as a farm on an unpaved road
#'   has: the car then takes the fastest way out to the rest of the streets, and
#'   the ban holds from there on. The same goes, backwards, for a destination.
#'   Those ways take no ferry that is to be avoided;
#' * when there is still no trip within the time limits, as few of them as
#'   possible are given up, tolls before ferries and ferries before unpaved
#'   streets. `not_avoided` says which.
#'
#' A destination on a one-way street meets the nearest street with two ways
#' instead only when no trip gets to its own within the time limits, whatever is
#' given up: a trip to its street that has to break the ban is given first.
#'
#' The columns `toll_distance`, `ferry_distance` and `unpaved_distance` have
#' the metres driven on each, those of the exceptions too.
#'
#' @section The format of 'OSRM':
#' With `format = "osrm"` each pair has one text, the JSON of a route answer
#' of 'OSRM' whose steps are the maneuvers, for the programs that read
#' those: `code`, two `waypoints` and one route with one leg. Its metres and
#' seconds are those of the table and `weight` is the seconds; `geometry`
#' is in the format of the argument of that name; `summary` has the two
#' streets with the most metres; `exit` is on both steps of a roundabout;
#' `intersections` has the junction of the maneuver alone. A pair without a
#' trip has `{"code":"NoRoute","message":"No route found between points"}`,
#' whatever the reason: no way for a car, a point far from any street, or a
#' trip over the time limit. There is no `distance` nor `hint` in the
#' waypoints, and no voice or banner instructions, annotations or lanes. On a
#' network built with `road_features = TRUE`, the intersection of a step along
#' a toll, a ferry or an unpaved street has `classes`, with those of `"toll"`,
#' `"ferry"` and `"unpaved"` that the step has.
#'
#' The steps are not always those 'OSRM' would give for the same way: every
#' road that ends at another, to both sides, is an `end of road`; a
#' `new name` is told only when both the name and the number change and the
#' street is followed for 200 m; `rotary` and `roundabout turn` are not
#' used; two turns to opposite sides less than 30 m apart that go straight
#' on are one junction; the bearing of a ring is that at its junction; and
#' every way out of a ring open to cars counts for `exit`, but for the
#' service ways passed (`highway=service`: driveways, car parks).
#'
#' @inheritParams travel_time_matrix
#' @param network A network built with
#'   `build_network(street_names = TRUE)`.
#' @param max_car_time The maximum time in minutes by car, which here is the
#'   whole trip, from street to street. `Inf`, the default, leaves only
#'   `max_trip_duration`.
#' @param max_trip_duration An integer, the maximum trip duration in
#'   minutes: of the time driven, the sum of the `duration` of a pair.
#'   Defaults to 120.
#' @param departure_datetime A `POSIXct`, or `NULL` (the default) for the
#'   current time. The times of a car do not depend on it: it is checked and
#'   changes nothing else.
#' @param walk_speed A number. Walking speed in km/h between the points and
#'   the streets. Defaults to 3.6. That way counts for no `distance`, no
#'   `duration` and no limit: the speed changes neither the pairs that have a
#'   trip nor the seconds of one. (Of ways that take the same seconds, a
#'   network with `car_hierarchy` may give another.)
#' @param all_to_all A logical. Whether to route from every origin to
#'   every destination (`TRUE`) or pair them row by row (`FALSE`, the
#'   default; a single origin or destination is repeated to match the
#'   other).
#' @param drop_geometry A logical. Whether to leave the lines out and
#'   return a table without geometry. It must be `FALSE` with
#'   `format = "osrm"`, which needs the lines.
#' @param format A string: `"table"` (the default), one row per maneuver, or
#'   `"osrm"`, one JSON text per pair (see "The format of 'OSRM'").
#' @param geometry A string, for `format = "osrm"` only: how the lines are
#'   written, `"polyline6"` (what `NULL`, the default, stands for) or
#'   `"polyline"`, encoded with 6 or 5 decimal places, or `"geojson"`.
#' @param driving_side A string, for `format = "osrm"` only: `"right"` (what
#'   `NULL`, the default, stands for) or `"left"`, the side of the road the
#'   steps report. It changes no maneuver.
#' @param avoid A character vector, what the trips keep off: any of `"toll"`,
#'   `"ferry"` and `"unpaved"`, or `NULL` (the default) for nothing. It needs a
#'   network built with `build_network(road_features = TRUE)`; any other is an
#'   error. See "Avoiding tolls, ferries and unpaved streets".
#'
#' @return With `format = "table"`, an `sf` of `LINESTRING`s in EPSG:4326
#'   or, with `drop_geometry = TRUE`, a table without geometry, with one row
#'   per maneuver, in the order they are driven, and the columns:
#'
#'   * `from_id`, `to_id`: the pair;
#'   * `step`: the number of the maneuver in its pair, from 1;
#'   * `type`: `"depart"`, `"turn"`, `"continue"` (a turn that stays on the
#'     same street), `"new name"`, `"merge"`, `"on ramp"`, `"off ramp"`,
#'     `"fork"`, `"end of road"`, `"roundabout"`, `"exit roundabout"` or
#'     `"arrive"`;
#'   * `modifier`: which way: `"straight"`, `"slight right"`, `"right"`,
#'     `"sharp right"`, `"uturn"`, `"sharp left"`, `"left"` or
#'     `"slight left"`; `NA` at the two ends;
#'   * `exit`: of a `"roundabout"`, the number of the exit taken, not
#'     counting the service ways passed (`highway=service`: driveways, car
#'     parks); `NA` for any other maneuver, and for a trip that ends on the
#'     ring;
#'   * `name`, `ref`, `destination`, `destination_ref`, `junction_ref`: the
#'     name of the street after the maneuver (for a roundabout, of the
#'     street taken out of it), its number, where it leads, the numbers of
#'     the roads it leads to and the number of the exit, as in
#'     [street_edges()]; `NA` where it has none;
#'   * `distance`, `duration`: the metres and the seconds driven from this
#'     maneuver to the next, 0 for the last;
#'   * `bearing_before`, `bearing_after`: the bearings the junction is
#'     reached and left by, degrees from north (0 to 359); `NA` before the
#'     first maneuver and after the last;
#'   * `lon`, `lat`: where it happens;
#'   * `toll_distance`, `ferry_distance`, `unpaved_distance`, only on a network
#'     built with `road_features = TRUE`: the metres of `distance` that have a
#'     toll, are on a ferry and are unpaved;
#'   * `not_avoided`, on such a network too: what `avoid` asked for and could
#'     not be avoided, its names with `;` between them, as in `"toll;ferry"`, and
#'     `""` when nothing was given up. It is the same in every row of a pair;
#'   * `geometry`: the line driven from this maneuver to the next (for the
#'     last, its place twice).
#'
#'   Pairs without a car trip have no rows. With `format = "osrm"`, a table
#'   with one row per pair, those without a trip included, and the columns
#'   `from_id`, `to_id` and `osrm`, the JSON text.
#'
#'   `r doc_output_class(sf = TRUE)` With "data.table", both are
#'   `data.table`s.
#' @family routing functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2, street_names = TRUE)
#' points <- read.csv(file.path(data_path, "spo_points.csv"))
#'
#' steps <- driving_directions(network, points[1, ], points[21, ],
#'                             drop_geometry = TRUE, n_threads = 2)
#' steps[, c("type", "modifier", "name", "destination", "distance")]
#'
#' # the same as a route answer of OSRM, in JSON
#' answer <- driving_directions(network, points[1, ], points[21, ],
#'                              format = "osrm", n_threads = 2)
#' substr(answer$osrm, 1, 150)
#'
#' # off the streets with a toll, on a network that knows them
#' network <- build_network(data_path, n_threads = 2, street_names = TRUE,
#'                          road_features = TRUE)
#' steps <- driving_directions(network, points[1, ], points[21, ], avoid = "toll",
#'                             drop_geometry = TRUE, n_threads = 2)
#' colSums(steps[, c("distance", "toll_distance", "unpaved_distance")])
driving_directions <- function(network,
                               origins,
                               destinations,
                               departure_datetime = NULL,
                               max_car_time = Inf,
                               max_trip_duration = 120L,
                               walk_speed = 3.6,
                               all_to_all = FALSE,
                               new_carspeeds = NULL,
                               carspeed_scale = 1,
                               n_threads = Inf,
                               verbose = FALSE,
                               progress = TRUE,
                               drop_geometry = FALSE,
                               format = "table",
                               geometry = NULL,
                               driving_side = NULL,
                               avoid = NULL) {
  kind <- output_class()
  assert_network(network)
  origins <- assign_points_input(origins, "origins", unique_ids = all_to_all)
  destinations <- assign_points_input(destinations, "destinations", unique_ids = all_to_all)
  od <- expand_od_pairs(origins, destinations, all_to_all)
  origins <- od$origins
  destinations <- od$destinations

  mode_list <- assign_mode("CAR", "WALK")
  departure <- assign_departure(departure_datetime, mode_list)
  max_car_time <- assign_max_street_time(max_car_time, NULL, max_trip_duration, "car")
  max_trip_duration <- assign_max_trip_duration(
    max_trip_duration, mode_list, max_trip_duration, max_trip_duration, max_car_time
  )
  check_speed(walk_speed, "walk")
  assert_flag(drop_geometry, "drop_geometry")
  osrm <- assign_osrm(format, geometry, driving_side, drop_geometry)
  threads <- assign_n_threads(n_threads)
  check_messages(verbose, progress)
  if (!rs_network_info(network$ptr)$street_names) {
    stop("driving_directions() needs the names of the streets, and the network ",
         "was built without them. Build it with ",
         "build_network(street_names = TRUE).", call. = FALSE)
  }
  avoid <- assign_avoid(avoid, network)
  scenario <- scenario_spec(new_carspeeds, carspeed_scale, NULL, network)
  if (is.null(osrm) && !drop_geometry && !requireNamespace("sf", quietly = TRUE)) {
    stop("Package 'sf' is needed for the geometry of driving directions; ",
         "install it or use 'drop_geometry = TRUE'.", call. = FALSE)
  }

  res <- raise_if_stopped(rs_driving_directions(
    network$ptr, origins$lat, origins$lon, destinations$lat, destinations$lon,
    departure$seconds, max_car_time, max_trip_duration, as.double(walk_speed),
    threads, drop_geometry, scenario, osrm, avoid
  ))
  if (!is.null(osrm)) {
    return(as_output(new_df(list(
      from_id = origins$id, to_id = destinations$id, osrm = res
    )), kind))
  }
  i <- res$pair
  columns <- setdiff(names(res), c("pair", "n_points", "x", "y"))
  out <- new_df(c(
    list(from_id = origins$id[i], to_id = destinations$id[i]), res[columns]
  ))
  if (drop_geometry) return(as_output(out, kind))
  out$geometry <- if (nrow(out) > 0) {
    linestring_sfc(res$n_points, res$x, res$y)
  } else {
    sf::st_sfc(sf::st_linestring(), crs = 4326)[0]
  }
  as_output_sf(sf::st_sf(out, crs = 4326), kind, data_table = TRUE)
}

# The arguments of the two formats of driving_directions() and match_trace():
# NULL for the table, c(geometry, driving_side) for the text of OSRM.
assign_osrm <- function(format, geometry, driving_side, drop_geometry) {
  assert_one_of(format, "format", c("table", "osrm"))
  if (!is.null(geometry)) assert_one_of(geometry, "geometry", c("polyline6", "polyline", "geojson"))
  if (!is.null(driving_side)) assert_one_of(driving_side, "driving_side", c("right", "left"))
  if (format == "table") {
    for (name in c("geometry", "driving_side")) {
      if (!is.null(get(name, inherits = FALSE))) {
        stop("'", name, "' is an argument of format = \"osrm\": leave it out with ",
             "format = \"table\".", call. = FALSE)
      }
    }
    return(NULL)
  }
  if (drop_geometry) {
    stop("format = \"osrm\" needs the lines: 'drop_geometry' must be FALSE.", call. = FALSE)
  }
  c(if (is.null(geometry)) "polyline6" else geometry,
    if (is.null(driving_side)) "right" else driving_side)
}

# What the trips keep off, without repeats (NULL for nothing); `mode_list` is
# that of the trips that may be by something else than a car.
assign_avoid <- function(avoid, network, mode_list = NULL) {
  if (is.null(avoid)) return(NULL)
  cm_assert(check_character(avoid, any.missing = FALSE), "avoid")
  for (name in avoid) assert_one_of(name, "avoid", c("toll", "ferry", "unpaved"))
  if (length(avoid) == 0) return(NULL)
  if (!is.null(mode_list) && (mode_list$transit || mode_list$direct_modes != "CAR")) {
    stop("'avoid' is for car trips without public transport: it goes with ",
         "mode = \"CAR\" alone.", call. = FALSE)
  }
  if (!rs_network_info(network$ptr)$road_features) {
    stop("'avoid' needs the tolls, ferries and unpaved streets, and the network ",
         "was built without them. Build it with ",
         "build_network(road_features = TRUE).", call. = FALSE)
  }
  unique(avoid)
}

# A string that is one of `choices`.
assert_one_of <- function(x, name, choices) {
  assert_string(x, name)
  if (!x %in% choices) {
    stop("'", name, "' must be ",
         paste0("\"", choices[-length(choices)], "\"", collapse = ", "),
         " or \"", choices[length(choices)], "\", not \"", x, "\".", call. = FALSE)
  }
  invisible(x)
}
