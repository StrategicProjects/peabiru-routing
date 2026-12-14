# Vehicles that run the trips of a date

The vehicles needed to run the timetable of a network on a date, trip by
trip: which trips each vehicle runs, how many vehicles are on a trip
along the day, and, per route, the vehicles used, the peak, the hours on
trips and the hours standing between trips.

## Usage

``` r
transit_vehicles(
  network,
  date,
  layover = 0,
  resolution = 300,
  terminal_radius = 0
)
```

## Arguments

- network:

  A network built with [`build_network()`](build_network.md).

- date:

  The date: a `Date` or a string in "YYYY-MM-DD" format.

- layover:

  Seconds a vehicle needs between reaching a terminal and leaving it on
  its next trip, when trips are chained. Defaults to 0: the fewest
  vehicles. Blocks of the feed are taken as they are.

- resolution:

  Seconds between the times of the table `in_service`. Defaults to 300.

- terminal_radius:

  Metres within which two terminals of a route are one place when trips
  are chained: stops at most this far apart in a straight line, directly
  or through other terminals of the route. Defaults to 0: a vehicle only
  leaves from the stop it arrived at.

## Value

A list of three tables:

- `blocks`, one row per trip of the day, by vehicle and then in the
  order the vehicle runs them: `vehicle` (from 1; numbered route by
  route and, within a route, by first departure), `route_id`, `block_id`
  (of a vehicle that runs a block of the feed; `NA` for chained trips),
  `trip_id` (that of the template for each departure of a frequency
  trip), `pattern` (as in [`transit_patterns()`](transit_patterns.md)),
  `departure` and `arrival` (seconds after midnight of the service day),
  `from_stop_id` and `to_stop_id` (`"<feed>:<stop_id>"`) and `order`
  (the position of the trip in its vehicle's day, from 1);

- `in_service`: `route_id` (`NA` in the rows of all routes together,
  which come last), `time` (every `resolution` seconds, from the
  multiple of it at or before the first departure of the day to the last
  one before the last arrival) and `vehicles` (trips under way at that
  time: departure \<= time \< arrival);

- `summary`, one row per route with trips on the date and a last one for
  all routes (`route_id` `NA`): `trips`, `vehicles`, `peak_vehicles` and
  `peak_time` (the most trips under way at once, at any time and not
  only at those of `in_service`, and the first time there are that
  many), `vehicle_hours` (hours on trips) and `layover_hours` (hours the
  vehicles stand between two of their trips).

A network without public transport, or a date without service, gives
tables without rows. Tables are tibbles by default;
`options(peabiru.output = "data.frame")` gives base `data.frame`s and
`options(peabiru.output = "data.table")` gives `data.table`s (see
[peabiru-package](peabiru-package.md)).

## Details

Where the trips of a route have a 'GTFS' `block_id`, a block is one
vehicle. The other trips of the route are chained: a vehicle that ends a
trip at a stop can run a later trip of the same route that leaves from
the same stop (or from a stop within `terminal_radius`), no sooner than
`layover` after it arrived. Trips are taken by departure, and each is
given the vehicle that has waited longest at its first stop, or a new
one. For that way of chaining the number of vehicles is exact: no other
assignment of the trips to vehicles that only leave from where they
arrived uses fewer.

Vehicles are never moved empty from one terminal to another, nor from a
route to another, so the count is what the timetable needs without
deadheading or interlining: a schedule with either can need fewer. A
block of the feed that has trips of two routes counts once in each, and
a block whose trips overlap in time takes as many vehicles as it needs.

Read the count between two numbers. It is an upper bound: with
`terminal_radius` 0 a vehicle is only chained where it arrived, and the
two directions of a route often end at different stops of one terminal,
so a feed without `block_id` can ask for many more vehicles than its
operator runs. And `peak_vehicles`, the most vehicles on a trip at one
time, is a lower bound that no chaining goes under. The count falls as
`terminal_radius` grows, with no value that suits every network: choose
it from how far apart the terminals of the routes are, and look at how
the count moves around the value chosen.

As in [`transit_supply()`](transit_supply.md), the trips are those whose
service runs on `date`, and a trip of `frequencies.txt` counts as its
departures (which are chained, whatever its `block_id`). The count of
this function is that of the timetable; the `vehicles` of
[`transit_supply()`](transit_supply.md) is a planning formula from the
headway and the cycle time.

## See also

Other network functions: [`build_network()`](build_network.md),
[`check_transit_availability()`](check_transit_availability.md),
[`find_snap()`](find_snap.md),
[`get_gtfs_errors()`](get_gtfs_errors.md),
[`save_network()`](save_network.md),
[`street_network_bbox()`](street_network_bbox.md),
[`street_network_to_sf()`](street_network_to_sf.md),
[`transit_network_to_sf()`](transit_network_to_sf.md),
[`transit_patterns()`](transit_patterns.md),
[`transit_supply()`](transit_supply.md)

## Examples

``` r
data_path <- system.file("extdata/spo", package = "peabiru")
network <- build_network(data_path, n_threads = 2)
fleet <- transit_vehicles(network, "2019-05-13")
head(fleet$summary)
#> # A tibble: 6 × 7
#>   route_id trips vehicles peak_vehicles peak_time vehicle_hours layover_hours
#>   <chr>    <int>    <int>         <int>     <int>         <dbl>         <dbl>
#> 1 2002-10    164      164            10     23700        131.             0  
#> 2 2105-10    135       71            19     27900        246.            44.6
#> 3 2161-10    148       79            16     28080        231.            15.6
#> 4 4491-10    114       63             9     45900        120.            25.3
#> 5 5290-10    192       28            26     36000        371.           103. 
#> 6 6450-51      3        3             3     25200          6.85           0  
head(fleet$blocks)
#> # A tibble: 6 × 10
#>   vehicle route_id block_id trip_id   pattern departure arrival from_stop_id    
#>     <int> <chr>    <chr>    <chr>       <int>     <int>   <int> <chr>           
#> 1       1 2002-10  NA       2002-10-0       0         0    2880 spo_gtfs:800016…
#> 2       2 2002-10  NA       2002-10-0       0     14400   17280 spo_gtfs:800016…
#> 3       3 2002-10  NA       2002-10-0       0     15300   18180 spo_gtfs:800016…
#> 4       4 2002-10  NA       2002-10-0       0     16200   19080 spo_gtfs:800016…
#> 5       5 2002-10  NA       2002-10-0       0     17100   19980 spo_gtfs:800016…
#> 6       6 2002-10  NA       2002-10-0       0     18000   20880 spo_gtfs:800016…
#> # ℹ 2 more variables: to_stop_id <chr>, order <int>
# vehicles of all routes on a trip, every half hour
all <- fleet$in_service[is.na(fleet$in_service$route_id), ]
head(all[all$time %% 1800 == 0, ])
#> # A tibble: 6 × 3
#>   route_id  time vehicles
#>   <chr>    <int>    <int>
#> 1 NA           0        6
#> 2 NA        1800       13
#> 3 NA        3600       15
#> 4 NA        5400        7
#> 5 NA        7200        2
#> 6 NA        9000        0

# terminals within 300 metres of each other as one place
near <- transit_vehicles(network, "2019-05-13", terminal_radius = 300)
tail(near$summary, 1)
#> # A tibble: 1 × 7
#>   route_id trips vehicles peak_vehicles peak_time vehicle_hours layover_hours
#>   <chr>    <int>    <int>         <int>     <int>         <dbl>         <dbl>
#> 1 NA        7948      617           535     28200         7581.         2313.
```
