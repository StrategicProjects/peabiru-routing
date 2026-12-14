# Travel times by bicycle, peabiru against r5r (the difference
# "bicycle-end-parts"). A point meets the streets on a street segment, and a
# trip starts (ends) on the part of that segment between the point and the
# segment's ends. peabiru times each part as that direction of the segment
# lets a cyclist travel it: ridden where cycling is allowed at `max_lts`,
# walked at `walk_speed` where it is not (a street above `max_lts`, or one
# that forbids cycling that way) and walking is allowed, ridden where
# neither is. r5r rides the parts at the origin at `bike_speed` and times
# the part at the destination by the mode of the search's state at the end
# of the segment. So:
#
# - where neither point has a walked part (both directions of the segment
#   each meets ridden at `max_lts`), a time is r5r's; with `max_lts = 4`
#   every part is ridden (a point links by bicycle only to a segment
#   cyclists may ride both ways), so every time is r5r's;
# - elsewhere a time is r5r's or later, by at most the extra seconds of the
#   two walked parts: `origin_extra_s` of the origin plus
#   `destination_extra_s` of the destination, where a point's extra is the
#   larger, over its walked parts, of the walk of the part less its ride,
#   each rounded as the search rounds it (peabiru_core::unstable::
#   bicycle_ends); a travel time in whole minutes is then at most
#   ceiling((origin_extra_s + destination_extra_s) / 60) minutes later;
# - between two points on the same street segment whose direction of travel
#   along it is walked, the trip straight along the segment is compared
#   with the one through the segment's ends, which the rounding of the
#   search can make a second faster than r5r's: such a time may be a minute
#   earlier than r5r's, and its bound is a second wider.
#
# bicycle_ends(network, points, ...) gives the parts of each point, from the
# installed peabiru (an internal function for this comparison only).
#
# bicycle_relation(pb, r5, from_ends, to_ends, limit, transit) compares two
# travel-time matrices (from_id, to_id, travel_time_p*) or two isochrones
# by lines (id, edge_index, travel_time_p50: there the destinations are the
# centroids of the street edges, and `to_ends` has their ends with the
# edge_index as id; see bicycle_lines_relation()). It returns the problems
# found (none: the relation holds) with the counts as the attribute
# "counts":
#
# - the same columns, of the same types;
# - every time in both tables within the bound above (`transit = TRUE`,
#   bicycle access to public transport: a later arrival at a stop can miss
#   a vehicle, so only "r5r's or later", the same-segment minute aside);
# - a pair in r5r's table only has r5r's time within its bound of `limit`
#   (with public transport: any, the bicycle access has a limit of its
#   own); a pair in peabiru's only is a same-segment pair at the limit;
# - expanded matrices (total_time, by departure minute; `arrival = FALSE`):
#   the least total_time of each pair is r5r's or later, to two tenths of
#   a minute (the total_time of a public transport trip is the sum of its
#   legs, each rounded to a tenth: a longer bicycle access to the same
#   vehicle moves time from the wait to the access, and the two roundings
#   can take up to two tenths off the sum; the sum can also be a tenth
#   below the time the search compared with the direct trip, which shows
#   where peabiru's direct trip is now slower; a same-segment pair as
#   above, a minute), and a pair may be in r5r's table only;
#   arrival matrices (`arrival = TRUE`): the latest departure of each pair
#   that arrives in time is r5r's or earlier (its total_time may then be
#   shorter or longer; a same-segment pair as above, a minute later), and
#   a pair may be in r5r's table only;
# - at least a quarter of the times are r5r's (`min_equal`; at max_lts = 1
#   on r5r's Porto Alegre sample, 45% are).
bicycle_relation <- function(pb, r5, from_ends, to_ends = from_ends, limit = 120,
                             transit = FALSE, min_equal = 0.25, arrival = FALSE) {
  strip <- function(x) {
    attr(x, ".internal.selfref") <- NULL
    x <- as.data.frame(x)
    if ("geometry" %in% names(x)) x$geometry <- NULL
    x
  }
  pb <- strip(pb)
  r5 <- strip(r5)
  problems <- character()
  if (!identical(names(pb), names(r5))) {
    problems <- sprintf("columns: peabiru [%s], r5r [%s]",
                        paste(names(pb), collapse = ","), paste(names(r5), collapse = ","))
    return(structure(problems, counts = NULL))
  }
  types <- vapply(pb, typeof, "") != vapply(r5, typeof, "")
  if (any(types)) {
    problems <- c(problems, paste("column types differ:", paste(names(pb)[types], collapse = ",")))
  }
  if ("total_time" %in% names(r5)) {
    return(bicycle_expanded_relation(pb, r5, problems, arrival, from_ends, to_ends))
  }
  cols <- grep("^travel_time_p", names(r5), value = TRUE)
  if (!length(cols)) return(structure("no travel time columns to compare", counts = NULL))
  lines <- "edge_index" %in% names(r5)
  keys <- if (lines) c("id", "edge_index") else c("from_id", "to_id")
  key <- function(x) paste(x[[keys[1]]], x[[keys[2]]], sep = "\r")
  m <- merge(data.frame(k = key(pb), pb[c(keys, cols)], check.names = FALSE),
             data.frame(k = key(r5), r5[c(keys, cols)], check.names = FALSE),
             by = "k", all = TRUE, suffixes = c(".pb", ".r5"))
  from <- ifelse(is.na(m[[paste0(keys[1], ".pb")]]), m[[paste0(keys[1], ".r5")]],
                 m[[paste0(keys[1], ".pb")]])
  fo <- from_ends[match(as.character(from), from_ends$id), ]
  if (anyNA(fo$id)) {
    return(structure(sprintf("%d origins without bicycle ends", sum(is.na(fo$id))), counts = NULL))
  }
  # (a point that links to no street has no ends, and no times either)
  walked <- function(e) e$forward %in% "W" | e$backward %in% "W"
  fo$origin_extra_s[is.na(fo$origin_extra_s)] <- 0L
  extra <- fo$origin_extra_s
  ridden <- !walked(fo)
  same <- rep(FALSE, nrow(m))
  if (!is.null(to_ends)) {
    to <- ifelse(is.na(m[[paste0(keys[2], ".pb")]]), m[[paste0(keys[2], ".r5")]],
                 m[[paste0(keys[2], ".pb")]])
    de <- to_ends[match(as.character(to), to_ends$id), ]
    if (anyNA(de$id)) {
      return(structure(sprintf("%d destinations without bicycle ends", sum(is.na(de$id))),
                       counts = NULL))
    }
    extra <- extra + ifelse(is.na(de$destination_extra_s), 0L, de$destination_extra_s)
    ridden <- ridden & !walked(de)
    same <- !is.na(fo$pair) & !is.na(de$pair) & fo$pair == de$pair & !ridden
  }
  # whole minutes: the seconds may cross ceiling(extra / 60) minute marks
  bound <- ceiling((extra + same) / 60)
  low <- -as.integer(same)
  counts <- list()
  for (c in cols) {
    a <- as.numeric(m[[paste0(c, ".pb")]])
    b <- as.numeric(m[[paste0(c, ".r5")]])
    both <- !is.na(a) & !is.na(b)
    d <- a - b
    high <- if (transit) Inf else bound
    bad <- both & ((ridden & !same & d != 0) | d < low | d > high)
    if (any(bad)) {
      i <- utils::head(which(bad), 6)
      problems <- c(problems, sprintf(
        "%s: %d times beyond the bound (%s)", c, sum(bad),
        paste0(m$k[i], ": ", b[i], " -> ", a[i], " (bound ", low[i], "..+", bound[i], ")",
               collapse = "; ") |> gsub(pattern = "\r", replacement = "->", fixed = TRUE)))
    }
    only_r5 <- is.na(a) & !is.na(b)
    away_r5 <- only_r5 & (if (transit) FALSE else b + bound < limit)
    if (any(away_r5)) {
      problems <- c(problems, sprintf("%s: %d pairs only in r5r, away from the limit", c,
                                      sum(away_r5)))
    }
    only_pb <- !is.na(a) & is.na(b)
    away_pb <- only_pb & !(same & a >= limit - 1)
    if (any(away_pb)) {
      problems <- c(problems, sprintf("%s: %d pairs only in peabiru", c, sum(away_pb)))
    }
    if (any(both) && mean(d[both] == 0) < min_equal) {
      problems <- c(problems, sprintf("%s: only %.1f%% of the times are r5r's", c,
                                      100 * mean(d[both] == 0)))
    }
    dd <- d[both]
    tab <- table(factor(pmin(pmax(dd, -1), 4), levels = -1:4))
    names(tab) <- c("-1", "0", "+1", "+2", "+3", ">3")
    counts[[c]] <- c(tab, ridden_pairs = sum(ridden & both), at_bound = sum(both & bound > 0 & d == bound),
                     only_r5r = sum(only_r5), only_peabiru = sum(only_pb),
                     max_extra_min = if (any(both)) max(dd) else 0L)
  }
  structure(problems, counts = counts)
}

# One line of counts for a report.
bicycle_relation_counts <- function(rel) {
  cn <- attr(rel, "counts")
  paste(vapply(names(cn), function(c) {
    x <- cn[[c]]
    paste0(c, ": ", paste(names(x), x, sep = " ", collapse = ", "))
  }, ""), collapse = "; ")
}

# The bicycle ends of `points` (id, lat, lon) on a peabiru `network`, with
# the speeds, highest level of traffic stress and new_lts of the call:
# id, pair, distance0_mm, distance1_mm, off_street_mm, forward, backward,
# origin_extra_s, destination_extra_s (see the top of this file).
bicycle_ends <- function(network, points, walk_speed = 3.6, bike_speed = 12, max_lts = 2L,
                         new_lts = NULL) {
  points <- as.data.frame(points)
  if (inherits(points, "sf") || "geometry" %in% names(points)) {
    xy <- sf::st_coordinates(sf::st_as_sf(points))
    points <- data.frame(id = points$id, lon = xy[, 1], lat = xy[, 2])
  }
  scen <- if (is.null(new_lts)) NULL
          else suppressWarnings(peabiru:::scenario_spec(NULL, 1, new_lts, network))
  x <- peabiru:::rs_bicycle_ends(network$ptr, as.double(points$lat), as.double(points$lon),
                                 as.double(walk_speed), as.double(bike_speed),
                                 as.integer(max_lts), scen)
  data.frame(id = as.character(points$id), as.data.frame(x), stringsAsFactors = FALSE)
}

# bicycle_relation() for two isochrones by lines from the origins of the
# arguments `args`: the destinations are the centroids of the street edges
# (as isochrone() routes to them); edges reached in 0 minutes are left out
# of both tables, so an edge only in peabiru's within its bound of 0 minutes
# is dropped first.
bicycle_lines_relation <- function(pb, r5, network, args, limit) {
  ends <- bicycle_ends_of(network, bicycle_points(args), args)
  e <- peabiru:::rs_street_edges(network$ptr)
  ok <- is.finite(e$lat) & is.finite(e$lon)
  cen <- data.frame(id = as.character(e$edge_index[ok]), lon = e$lon[ok], lat = e$lat[ok])
  to <- bicycle_ends_of(network, cen, args)
  pb <- as.data.frame(pb)
  k <- function(z) paste(z$id, z$edge_index)
  oe <- ends$origin_extra_s[match(as.character(pb$id), ends$id)]
  de <- to$destination_extra_s[match(as.character(pb$edge_index), to$id)]
  up <- ceiling((ifelse(is.na(oe), 0, oe) + ifelse(is.na(de), 0, de) + 1) / 60)
  low <- !k(pb) %in% k(as.data.frame(r5)) & pb$travel_time_p50 <= up
  bicycle_relation(pb[!low, ], r5, ends, to, limit = limit, transit = has_transit(args$mode))
}

# bicycle_ends() for the arguments `args` of a routing call (its
# walk_speed, bike_speed, max_lts and new_lts, with the defaults).
bicycle_ends_of <- function(network, points, args) {
  get <- function(n, d) if (is.null(args[[n]])) d else args[[n]]
  bicycle_ends(network, points, get("walk_speed", 3.6), get("bike_speed", 12),
               get("max_lts", 2L), args$new_lts)
}

# Whether the times of a call with `mode` and arguments `args` may differ
# from r5r's by the bicycle's end parts: the bicycle is the mode of the
# direct trip or of the access (not the egress: that leg is timed from a
# table of distances, which does not look at the level of traffic stress)
# and max_lts is below 4.
bicycle_changes <- function(mode, args) {
  "BICYCLE" %in% toupper(mode) && !identical(as.integer(args$max_lts), 4L)
}

has_transit <- function(mode) {
  any(c("TRANSIT", "TRAM", "SUBWAY", "RAIL", "BUS", "FERRY", "CABLE_CAR", "GONDOLA",
        "FUNICULAR") %in% toupper(mode))
}

# The limit of a call's bicycle times: max_trip_duration (120 by default),
# and without public transport max_bike_time too.
bicycle_limit <- function(args) {
  limit <- if (is.null(args$max_trip_duration)) 120 else args$max_trip_duration
  if (!has_transit(args$mode) && !is.null(args$max_bike_time)) {
    limit <- min(limit, args$max_bike_time)
  }
  limit
}

# The origins and destinations of a call's arguments (named, or the first
# two unnamed ones), as id, lon, lat (each id once).
bicycle_points <- function(args) {
  pick <- function(x) {
    if (is.null(x)) return(NULL)
    if (inherits(x, "sf")) {
      xy <- sf::st_coordinates(x)
      return(data.frame(id = as.character(x$id), lon = xy[, 1], lat = xy[, 2]))
    }
    x <- as.data.frame(x)
    data.frame(id = as.character(x$id), lon = x$lon, lat = x$lat)
  }
  # (the origins and destinations may be the first two unnamed arguments)
  pos <- if (is.null(names(args))) args else args[!nzchar(names(args))]
  o <- if (is.null(args$origins) && length(pos) >= 1) pos[[1]] else args$origins
  d <- if (is.null(args$destinations) && length(pos) >= 2) pos[[2]] else args$destinations
  p <- rbind(pick(o), pick(d))
  p[!duplicated(p$id), ]
}

# Accessibility by bicycle against r5r's: the same rows and columns, and
# each accessibility r5r's or lower (later or fewer times; the decay
# functions do not increase with the time), to a relative 1e-12.
bicycle_accessibility_relation <- function(pb, r5) {
  pb <- as.data.frame(pb)
  r5 <- as.data.frame(r5)
  if (!identical(names(pb), names(r5))) {
    return(structure("columns differ", counts = NULL))
  }
  other <- setdiff(names(r5), "accessibility")
  if (!identical(pb[other], r5[other])) {
    return(structure("the rows (all columns but accessibility) differ", counts = NULL))
  }
  a <- pb$accessibility
  b <- r5$accessibility
  over <- a > b + 1e-12 * pmax(1, abs(b))
  problems <- if (any(over)) {
    sprintf("accessibility: %d rows above r5r's (by up to %g)", sum(over), max(a[over] - b[over]))
  } else character()
  structure(problems, counts = list(accessibility = c(
    rows = length(a), equal = sum(a == b), lower = sum(a < b),
    total_change_pct = if (sum(b) > 0) round(100 * (sum(a) / sum(b) - 1), 3) else 0)))
}

# The expanded and arrival matrices of bicycle_relation().
bicycle_expanded_relation <- function(pb, r5, problems, arrival, from_ends, to_ends) {
  key <- function(x) paste(x$from_id, x$to_id, sep = "\r")
  col <- if (arrival) "departure_time" else "total_time"
  f <- if (arrival) function(v) max(v, na.rm = TRUE) else function(v) min(v, na.rm = TRUE)
  keep <- function(x) x[!is.na(x[[col]]), ]
  a <- tapply(keep(pb)[[col]], key(keep(pb)), f)
  b <- tapply(keep(r5)[[col]], key(keep(r5)), f)
  both <- intersect(names(a), names(b))
  only_pb <- setdiff(names(a), names(b))
  if (length(only_pb)) {
    problems <- c(problems, sprintf("%s: %d pairs only in peabiru", col, length(only_pb)))
  }
  # a same-segment pair whose direction along it is walked: a minute
  # earlier (a departure a minute later)
  ids <- matrix(unlist(strsplit(both, "\r", fixed = TRUE)), ncol = 2, byrow = TRUE)
  fo <- from_ends[match(ids[, 1], from_ends$id), ]
  de <- to_ends[match(ids[, 2], to_ends$id), ]
  walked <- function(e) e$forward %in% "W" | e$backward %in% "W"
  same <- !is.na(fo$pair) & !is.na(de$pair) & fo$pair == de$pair & (walked(fo) | walked(de))
  if (arrival) {
    sec <- function(t) vapply(strsplit(t, ":", fixed = TRUE),
                              function(v) sum(as.numeric(v) * c(3600, 60, 1)), 0)
    late <- sec(a[both]) - sec(b[both])
    bad <- late > ifelse(same, 60, 0)
    what <- "departures later than r5r's"
  } else {
    bad <- a[both] < b[both] - ifelse(same, 1, 0.2) - 1e-9
    what <- "least times earlier than r5r's by more than two tenths"
  }
  if (any(bad)) {
    i <- utils::head(which(bad), 4)
    problems <- c(problems, sprintf("%s: %d %s (%s)", col, sum(bad), what, gsub(
      "\r", "->", paste0(both[i], ": ", b[both][i], " -> ", a[both][i], collapse = "; "),
      fixed = TRUE)))
  }
  counts <- list()
  counts[[col]] <- c(pairs = length(both), equal = sum(a[both] == b[both]),
                     changed = sum(a[both] != b[both]),
                     only_r5r = length(setdiff(names(b), names(a))), only_peabiru = length(only_pb))
  structure(problems, counts = counts)
}
