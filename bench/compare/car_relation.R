# Travel times that involve a car, peabiru against r5r (the difference
# "car-turn-at-destination"). peabiru counts the turn from the last street
# onto the destination's street segment (0 to 90 seconds) and times the part
# of the segment at the speed of the direction driven, where r5r adds that
# part to the earliest time at either end of the segment at the forward
# direction's speed. So a time by car to a point is r5r's or up to 90
# seconds longer (rarely shorter, where the direction driven is faster than
# the forward one), which in whole minutes is r5r's minute less one to plus
# two. Used by bench/compare/testthat/helper-r5r.R and the comparison
# scripts.
#
# On a network with turn restrictions (`restricted = TRUE`) two more things
# move the times (the difference "car-fastest-in-restrictions" and the turn
# restriction at the destination): peabiru keeps the fastest way through a
# turn restriction where r5r keeps the first to reach a street, so a time
# can be up to a minute shorter still (r5r's less two); and a restriction
# that forbids the turn onto the destination's segment sends the car round,
# so a few times are more than two minutes longer. Measured on the city of
# Porto Alegre (1,354 restrictions, 1,536 points of a 700 m grid, 1,601,519
# pairs, r5r 2.5.0): 7,814 pairs one minute less than r5r, 1,335,104
# equal, 256,735 one more, 1,313 two more and 553 (0.035%) three to five
# more; no pair two less, none in one table only. (That is of 0.1.10; with the
# via ways that other streets cut kept whole, 7,812, 1,334,243, 257,598, 1,313
# and 553.) With `restricted = TRUE`
# a time may be r5r's less two, and up to 0.1% of the times (counted) more
# than two minutes later.
#
# Where the network also has GTFS feeds (`cut = TRUE`), the stops cut streets
# that turn restrictions are on. r5r's restrictions lose their turn there and
# peabiru's do not (the difference "car-restrictions-on-cut-streets"), so a
# time can be many minutes shorter, where r5r goes round a street that a
# mandatory turn has closed, and a pair can be within the limit in
# peabiru only. On the same points with the two feeds: 197,392 pairs
# (12.3%) two to fourteen minutes less than r5r, 143,948 one less,
# 1,049,612 equal, 208,829 one more, 1,326 two more and 367 (0.023%) three to
# five more; 35 in peabiru only. With `cut = TRUE` up to 15% of the times
# (counted) may be earlier than r5r's less two, and the mean may be too.
#
# car_relation(pb, r5, limit, car_limit) compares two tables of the same
# function: a travel-time matrix (from_id, to_id, travel_time_p*), an
# expanded or arrival matrix (the least total_time of each from_id, to_id) or an isochrone by lines (travel_time_p50 by id and
# edge_index). It returns the problems found (none: the relation holds)
# with the counts as the attribute "counts":
#
# - the two tables have the same columns, of the same types;
# - every time found in both is r5r's less one to plus two minutes, except
#   where a car leg has a limit of its own (`car_limit`, max_car_time with
#   public transport): the turn can take a car leg over it, and the trip
#   then takes another way (a later one: never more than a minute earlier);
#   in expanded and arrival matrices up to 2% of the pairs may be beyond
#   (see below);
# - a pair (row) found in one table only has a time within a minute of the
#   limit `limit` in the other (the turn takes it over the limit, or the
#   faster direction under it), or again a car leg over `car_limit`;
# - at least half of the times are r5r's (`min_equal`), and they are later
#   on average.
car_relation <- function(pb, r5, limit = 120, car_limit = NULL, min_equal = 0.5,
                         restricted = FALSE, cut = FALSE) {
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
    problems <- c(problems, sprintf("columns: peabiru [%s], r5r [%s]",
                                    paste(names(pb), collapse = ","), paste(names(r5), collapse = ",")))
    return(structure(problems, counts = NULL))
  }
  types <- vapply(pb, typeof, "") != vapply(r5, typeof, "")
  if (any(types)) {
    problems <- c(problems, paste("column types differ:", paste(names(pb)[types], collapse = ",")))
  }
  if (any(startsWith(names(r5), "travel_time_p")) && "edge_index" %in% names(r5)) {
    keys <- intersect(c("id", "edge_index"), names(r5))
    cols <- grep("^travel_time_p", names(r5), value = TRUE)
  } else if (any(startsWith(names(r5), "travel_time_p"))) {
    keys <- c("from_id", "to_id")
    cols <- grep("^travel_time_p", names(r5), value = TRUE)
  } else if ("total_time" %in% names(r5)) {
    # the least time of each pair: a longer car leg can move a trip to
    # another departure minute (arrival matrices) or draw, and the times
    # have fractions of a minute (so the share of equal times is not
    # checked)
    keys <- c("from_id", "to_id")
    cols <- "total_time"
    min_equal <- 0
  } else {
    return(structure("no travel time columns to compare", counts = NULL))
  }
  key <- function(x) do.call(paste, c(unname(as.list(x[keys])), sep = "\r"))
  a_all <- data.frame(k = key(pb), pb[cols], check.names = FALSE)
  b_all <- data.frame(k = key(r5), r5[cols], check.names = FALSE)
  if (anyDuplicated(a_all$k) || anyDuplicated(b_all$k)) {
    # several rows per key (expanded matrices with several options): the
    # least time of each key
    agg <- function(x) stats::aggregate(x[cols], list(k = x$k), min, na.rm = FALSE)
    a_all <- agg(a_all)
    b_all <- agg(b_all)
  }
  m <- merge(a_all, b_all, by = "k", all = TRUE, suffixes = c(".pb", ".r5"))
  counts <- list()
  for (c in cols) {
    a <- as.numeric(m[[paste0(c, ".pb")]])
    b <- as.numeric(m[[paste0(c, ".r5")]])
    one <- is.na(a) != is.na(b)
    both <- !is.na(a) & !is.na(b)
    d <- a[both] - b[both]
    away <- one & ifelse(is.na(a), b, a) < limit - 1
    low <- if (restricted) -2 else -1
    big <- d < low | d > 2
    over_car <- if (is.null(car_limit)) rep(FALSE, length(d)) else d > 2
    # with turn restrictions, a forbidden turn onto the destination's
    # segment: tolerated in up to 0.1% of the pairs (counted)
    detour <- restricted & d > 2
    if (restricted && mean(detour) > 0.001) {
      problems <- c(problems, sprintf("%s: %d times more than two minutes beyond r5r's (over 0.1%%)",
                                      c, sum(detour)))
    }
    big <- big & !detour
    # restrictions on streets that stops cut: counted, in up to 15%
    earlier <- cut & d < low
    if (cut && mean(earlier) > 0.15) {
      problems <- c(problems, sprintf("%s: %d times earlier than r5r's less two minutes (over 15%%)",
                                      c, sum(earlier)))
    }
    big <- big & !earlier
    # expanded and arrival matrices hold the trip of each departure minute
    # (arrival: the latest departure that arrives in time), not the least
    # time: a longer car leg can switch a trip to another one up to a few
    # minutes shorter; tolerated in up to 2% of the pairs (counted)
    # With public transport, a car leg a second faster (where the direction
    # driven is faster than the forward one) can also come under its own
    # limit and make a trip minutes earlier: tolerated in as many.
    tolerated <- (c == "total_time" || !is.null(car_limit)) && mean(big & !over_car) <= 0.02
    if (any(big & !over_car) && !tolerated) {
      problems <- c(problems, sprintf("%s: %d times beyond r5r's %d..+2 minutes (%s)", c,
                                      sum(big & !over_car), low,
                                      paste(utils::head(unique(d[big & !over_car]), 6), collapse = ",")))
    }
    # away from the limit, only a car leg over its own limit loses a pair
    # (in peabiru's table), and nothing gains one
    if (!cut && any(away & is.na(b))) {
      problems <- c(problems, sprintf("%s: %d pairs only in peabiru, away from the limit", c,
                                      sum(away & is.na(b))))
    }
    if (is.null(car_limit) && any(away & is.na(a))) {
      problems <- c(problems, sprintf("%s: %d pairs only in r5r, away from the limit", c,
                                      sum(away & is.na(a))))
    }
    if (length(d) && mean(d == 0) < min_equal) {
      problems <- c(problems, sprintf("%s: only %.1f%% of the times are r5r's", c, 100 * mean(d == 0)))
    }
    if (!cut && length(d) && mean(d) < 0) {
      problems <- c(problems, sprintf("%s: earlier than r5r's on average (%.3f)", c, mean(d)))
    }
    tab <- table(factor(pmin(pmax(d, -2), 3), levels = -2:3))
    names(tab) <- c("<-1", "-1", "0", "+1", "+2", ">2")
    counts[[c]] <- c(tab, detour = sum(detour), earlier = sum(earlier), beyond_tolerated = if (tolerated) sum(big & !over_car) else 0L, only_one = sum(one), only_r5r_away = sum(away & is.na(a)))
  }
  structure(problems, counts = counts)
}

# One line of counts for a report.
car_relation_counts <- function(rel) {
  cn <- attr(rel, "counts")
  paste(vapply(names(cn), function(c) {
    x <- cn[[c]]
    paste0(c, ": ", paste(names(x), x, sep = " ", collapse = ", "))
  }, ""), collapse = "; ")
}
