test_that("transit_supply gives the supply of a date by route and direction", {
  net <- fixture_network()
  x <- transit_supply(net, "2019-05-13")
  expect_identical(class(x), c("tbl_df", "tbl", "data.frame"))
  expect_identical(vapply(x, typeof, ""), c(
    route_id = "character", route_short_name = "character", mode = "character",
    direction_id = "integer", band = "integer", band_start = "integer",
    band_end = "integer", trips = "integer", first_departure = "integer",
    last_departure = "integer", headway_mean = "double", headway_max = "integer",
    running_time_median = "double", running_time_p10 = "double",
    running_time_p90 = "double", distance = "double", speed_kmh = "double",
    vehicle_hours = "double", vehicle_km = "double", cycle_time = "double",
    vehicles = "integer", cycle_assumed = "logical"
  ))
  expect_true(nrow(x) > 0L)
  expect_true(all(x$band == 1L & x$band_start == 0L))
  expect_true(all(x$band_end >= 86400L & x$band_end %% 3600L == 0L))
  expect_true(all(x$direction_id %in% c(0L, 1L, NA)))
  expect_false(is.unsorted(match(x$route_id, unique(x$route_id))))
  expect_true(all(x$first_departure <= x$last_departure))
  expect_true(all(x$last_departure < x$band_end))
  expect_true(all(x$running_time_p10 <= x$running_time_median &
                    x$running_time_median <= x$running_time_p90))
  many <- x$trips > 1L
  expect_identical(is.na(x$headway_mean), !many)
  expect_equal(x$headway_mean[many],
               ((x$last_departure - x$first_departure) / (x$trips - 1L))[many])
  expect_true(all(x$headway_max[many] >= x$headway_mean[many]))
  expect_equal(x$speed_kmh, x$distance / x$running_time_median * 3.6)
  expect_equal(x$vehicle_km, x$trips * x$distance / 1000)
  # the cycle: both directions and two layovers of 10 minutes, or twice one
  expect_false(anyNA(x$cycle_time))
  one <- x$cycle_assumed
  expect_equal(x$cycle_time[one], 2 * x$running_time_median[one] + 1200)
  both <- x[!one, ]
  expect_true(all(table(both$route_id) == 2L))
  sums <- tapply(both$running_time_median, both$route_id, sum)
  expect_equal(both$cycle_time, as.numeric(sums[both$route_id]) + 1200)
  expect_identical(x$vehicles[many], as.integer(ceiling((x$cycle_time / x$headway_mean)[many])))
  expect_true(all(is.na(x$vehicles[!many])))

  # the same trips whatever the rows and the bands, and the same hours
  bands <- list(c("00:00", "07:00"), c("07:00", "09:30:00"), c("09:30", "40:00"))
  for (by in list(c("direction_id", "route_id"), "route_id", "pattern")) {
    y <- transit_supply(net, as.Date("2019-05-13"), time_bands = bands, by = by)
    expect_identical(sum(y$trips), sum(x$trips))
    expect_equal(sum(y$vehicle_hours), sum(x$vehicle_hours))
    expect_true(all(y$band %in% 1:3))
    expect_identical(y$band_start, c(0L, 25200L, 34200L)[y$band])
    expect_identical(y$band_end, c(25200L, 34200L, 144000L)[y$band])
    expect_true(all(y$first_departure >= y$band_start & y$last_departure < y$band_end))
  }
  expect_identical(names(y)[1:4], c("pattern", "route_id", "route_short_name", "mode"))
  expect_false("direction_id" %in% names(y))
  expect_true(all(y$cycle_assumed))
  r <- transit_supply(net, "2019-05-13", by = "route_id")
  expect_identical(names(r)[1:4], c("route_id", "route_short_name", "mode", "band"))
  expect_true(all(is.na(r$cycle_time)) && all(is.na(r$vehicles)) && all(is.na(r$cycle_assumed)))
  expect_identical(r$route_id, unique(x$route_id))
  # bands as a data frame, in any order; a trip outside them is left out
  df <- data.frame(start = c("09:30", "07:00"), end = c("12:00", "09:30"))
  z <- transit_supply(net, "2019-05-13", time_bands = df, by = "pattern")
  w <- y[y$band == 2L, ]
  expect_equal(z[z$band == 2L, -5], w[, -5], ignore_attr = TRUE)
  expect_true(sum(z$trips) < sum(x$trips))
  # a layover changes the cycle only
  l <- transit_supply(net, "2019-05-13", layover = 0)
  expect_equal(l$cycle_time, x$cycle_time - 1200)
  expect_identical(l[setdiff(names(l), c("cycle_time", "vehicles"))],
                   x[setdiff(names(x), c("cycle_time", "vehicles"))])
  # a date without service
  expect_identical(nrow(transit_supply(net, "2031-01-01")), 0L)
  expect_identical(names(transit_supply(net, "2031-01-01")), names(x))
})

test_that("transit_supply checks its arguments", {
  net <- fixture_network()
  expect_error(transit_supply(list(), "2019-05-13"), "peabiru_network")
  expect_error(transit_supply(net), "date")
  expect_error(transit_supply(net, "13/05/2019"), "YYYY-MM-DD")
  expect_error(transit_supply(net, "2019-02-30"), "logically invalid")
  expect_error(transit_supply(net, c("2019-05-13", "2019-05-14")), "single")
  expect_error(transit_supply(net, 20190513), "single")
  expect_error(transit_supply(net, "2019-05-13", by = "trip_id"), "`by` must be")
  expect_error(transit_supply(net, "2019-05-13", by = c("pattern", "route_id")), "`by` must be")
  expect_error(transit_supply(net, "2019-05-13", layover = -1), "layover")
  expect_error(transit_supply(net, "2019-05-13", layover = 1.5), "layover")
  expect_error(transit_supply(net, "2019-05-13", time_bands = "07:00"), "data frame")
  expect_error(transit_supply(net, "2019-05-13", time_bands = list()), "at least one band")
  expect_error(transit_supply(net, "2019-05-13", time_bands = list(c("07:00", "08:00", "09:00"))),
               "length 2")
  expect_error(transit_supply(net, "2019-05-13", time_bands = list(c("7h", "08:00"))),
               "time of day")
  expect_error(transit_supply(net, "2019-05-13", time_bands = list(c("07:00", "08:60"))),
               "time of day")
  expect_error(transit_supply(net, "2019-05-13", time_bands = data.frame(start = 7, end = 8)),
               "time of day")
  expect_error(transit_supply(net, "2019-05-13", time_bands = data.frame(from = "07:00")),
               "start")
  expect_error(transit_supply(net, "2019-05-13", time_bands = list(c("08:00", "08:00"))),
               "band 1 ends")
  expect_error(transit_supply(net, "2019-05-13",
                              time_bands = list(c("07:00", "09:00"), c("08:00", "10:00"))),
               "bands 1 and 2 overlap")
})

test_that("transit_vehicles gives the vehicles of a date", {
  net <- fixture_network()
  x <- transit_vehicles(net, "2019-05-13")
  expect_identical(names(x), c("blocks", "in_service", "summary"))
  for (t in x) expect_identical(class(t), c("tbl_df", "tbl", "data.frame"))
  b <- x$blocks
  expect_identical(vapply(b, typeof, ""), c(
    vehicle = "integer", route_id = "character", block_id = "character",
    trip_id = "character", pattern = "integer", departure = "integer",
    arrival = "integer", from_stop_id = "character", to_stop_id = "character",
    order = "integer"
  ))
  expect_identical(vapply(x$in_service, typeof, ""),
                   c(route_id = "character", time = "integer", vehicles = "integer"))
  expect_identical(vapply(x$summary, typeof, ""), c(
    route_id = "character", trips = "integer", vehicles = "integer",
    peak_vehicles = "integer", peak_time = "integer", vehicle_hours = "double",
    layover_hours = "double"
  ))
  # every trip of the day in one vehicle, in order, none on two trips at once
  supply <- transit_supply(net, "2019-05-13")
  expect_identical(nrow(b), sum(supply$trips))
  expect_identical(unique(b$vehicle), seq_len(max(b$vehicle)))
  expect_identical(b$order, sequence(as.integer(table(b$vehicle))))
  same <- b$vehicle[-1] == b$vehicle[-nrow(b)]
  expect_true(all((b$departure[-1] >= b$arrival[-nrow(b)])[same]))
  expect_true(all((b$from_stop_id[-1] == b$to_stop_id[-nrow(b)])[same]))
  expect_true(all((b$route_id[-1] == b$route_id[-nrow(b)])[same]))
  # the fixture has no blocks, and its stops are those of the patterns
  expect_true(all(is.na(b$block_id)))
  expect_true(all(b$from_stop_id %in% transit_patterns(net)$pattern_stops$stop_id))

  s <- x$summary
  all <- nrow(s)
  expect_identical(which(is.na(s$route_id)), all)
  expect_identical(s$trips[all], nrow(b))
  expect_identical(s$vehicles[all], max(b$vehicle))
  expect_identical(sum(s$vehicles[-all]), s$vehicles[all])
  expect_identical(s$vehicles[-all],
                   as.integer(tapply(b$vehicle, factor(b$route_id, s$route_id[-all]),
                                     function(v) length(unique(v)))))
  expect_equal(s$vehicle_hours[all], sum(b$arrival - b$departure) / 3600)
  expect_equal(s$vehicle_hours[all], sum(supply$vehicle_hours))
  expect_equal(s$layover_hours[all], sum((b$departure[-1] - b$arrival[-nrow(b)])[same]) / 3600)
  expect_true(all(s$peak_vehicles <= s$vehicles))

  # in service: every 5 minutes, the routes adding up to the last block of rows
  t <- x$in_service
  times <- unique(t$time)
  expect_identical(nrow(t), length(times) * all)
  expect_true(all(diff(times) == 300L) && times[1] %% 300L == 0L)
  expect_true(times[1] <= min(b$departure) && max(times) < max(b$arrival))
  total <- t$vehicles[is.na(t$route_id)]
  expect_identical(total, as.integer(tapply(t$vehicles[!is.na(t$route_id)],
                                            t$time[!is.na(t$route_id)], sum)))
  at <- times[which.max(total)]
  expect_identical(max(total), sum(b$departure <= at & at < b$arrival))
  expect_true(max(total) <= s$peak_vehicles[all])
  expect_true(abs(sum(total) * 300 / 3600 - s$vehicle_hours[all]) <= nrow(b) * 300 / 3600)

  # a layover and terminals that are one place
  l <- transit_vehicles(net, "2019-05-13", layover = 600)$summary
  expect_true(all(l$vehicles >= s$vehicles) && l$vehicles[all] > s$vehicles[all])
  near <- transit_vehicles(net, "2019-05-13", terminal_radius = 500, resolution = 3600)
  expect_true(near$summary$vehicles[all] < s$vehicles[all])
  expect_identical(near$summary$trips, s$trips)
  expect_identical(near$summary$peak_vehicles, s$peak_vehicles)
  expect_true(all(diff(unique(near$in_service$time)) == 3600L))
  # a date without service
  none <- transit_vehicles(net, as.Date("2031-01-01"))
  expect_identical(vapply(none, nrow, 0L), c(blocks = 0L, in_service = 0L, summary = 0L))
  expect_identical(lapply(none, names), lapply(x, names))
})

test_that("transit_vehicles checks its arguments", {
  net <- fixture_network()
  expect_error(transit_vehicles(list(), "2019-05-13"), "peabiru_network")
  expect_error(transit_vehicles(net, "2019-13-01"), "logically invalid")
  expect_error(transit_vehicles(net, "2019-05-13", layover = -1), "layover")
  expect_error(transit_vehicles(net, "2019-05-13", resolution = 0), "resolution")
  expect_error(transit_vehicles(net, "2019-05-13", resolution = 0.5), "resolution")
  expect_error(transit_vehicles(net, "2019-05-13", terminal_radius = -1), "terminal_radius")
  expect_error(transit_vehicles(net, "2019-05-13", terminal_radius = Inf), "terminal_radius")
})

test_that("the supply tables honour peabiru.output", {
  local_output("data.frame")
  net <- fixture_network()
  expect_identical(class(transit_supply(net, "2019-05-13")), "data.frame")
  for (t in transit_vehicles(net, "2019-05-13")) expect_identical(class(t), "data.frame")
  skip_if_not_installed("data.table")
  local_output("data.table")
  expect_s3_class(transit_supply(net, "2019-05-13"), "data.table")
  for (t in transit_vehicles(net, "2019-05-13")) expect_s3_class(t, "data.table")
})

test_that("transit_supply says when routes have no direction_id", {
  local_output("data.frame")
  notes <- function(expr) {
    n <- 0L
    text <- NULL
    value <- withCallingHandlers(expr, peabiru_supply_direction = function(m) {
      n <<- n + 1L
      text <<- conditionMessage(m)
      invokeRestart("muffleMessage")
    })
    list(n = n, text = text, value = value)
  }
  # every route of the fixture has directions
  spo <- notes(transit_supply(fixture_network(), "2019-05-13"))
  expect_identical(spo$n, 0L)
  expect_false(anyNA(spo$value$direction_id))

  # the feed of the Trensurb, in Porto Alegre, has none
  net <- poa_network()
  x <- notes(transit_supply(net, "2019-05-13"))
  expect_identical(x$n, 1L)
  without <- unique(x$value$route_id[is.na(x$value$direction_id)])
  expect_gt(length(without), 0)
  expect_match(x$text, paste0("^", length(without), " routes? of the result ha(s|ve) trips ",
                              "without direction_id"))
  expect_match(x$text, "by = \"pattern\"", fixed = TRUE)
  expect_match(x$text, "transit_vehicles()", fixed = TRUE)
  expect_message(transit_supply(net, "2019-05-13"), class = "peabiru_supply_direction")
  # the table is the same, and has no column of the note
  expect_identical(suppressMessages(transit_supply(net, "2019-05-13")), x$value)
  expect_false("direction_note" %in% names(x$value))
  # one row where a direction would have about half the trips
  mixed <- x$value[is.na(x$value$direction_id), ]
  expect_true(all(mixed$cycle_assumed))
  for (by in c("route_id", "pattern")) {
    expect_identical(notes(transit_supply(net, "2019-05-13", by = by))$n, 0L)
  }
})
