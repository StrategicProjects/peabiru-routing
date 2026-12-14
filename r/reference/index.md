# Package index

## Networks

Build a network once from a directory with an OpenStreetMap `.pbf` and
GTFS feeds, and keep it in a file to read it back in later sessions.

- [`build_network()`](build_network.md) : Build a transport network
- [`save_network()`](save_network.md)
  [`load_network()`](save_network.md) : Save a network to a file and
  read it back

## Travel times

Travel-time matrices by street or by public transport, summarised over
the departure window or trip by trip.

- [`travel_time_matrix()`](travel_time_matrix.md) : Calculate travel
  time matrix between origin destination pairs considering a departure
  time
- [`expanded_travel_time_matrix()`](expanded_travel_time_matrix.md) :
  Calculate minute-by-minute travel times between origin destination
  pairs
- [`arrival_travel_time_matrix()`](arrival_travel_time_matrix.md) :
  Calculate travel time matrix between origin destination pairs
  considering a time of arrival

## Accessibility

- [`accessibility()`](accessibility.md) : Calculate access to
  opportunities

## Fares

Fare structures (how much each ride and transfer costs), which the
routing functions take, and the trade-off between travel time and fare.

- [`setup_fare_structure()`](setup_fare_structure.md) : Setup a fare
  structure to calculate the monetary costs of trips
- [`read_fare_structure()`](read_fare_structure.md) : Read a fare
  structure object from a file
- [`write_fare_structure()`](write_fare_structure.md) : Write a fare
  structure object to disk
- [`pareto_frontier()`](pareto_frontier.md) : Calculate travel time and
  monetary cost Pareto frontier

## Isochrones and itineraries

The areas or street segments reached from each origin within each
cutoff, and the legs of each trip.

- [`isochrone()`](isochrone.md) : Estimate isochrones from a given
  location
- [`detailed_itineraries()`](detailed_itineraries.md) : Detailed
  itineraries between origin-destination pairs

## Trip options

A multi-criteria trip planner: every trip worth considering on time,
fare, transfers and walking.

- [`trip_options()`](trip_options.md) : Trip options between
  origin-destination pairs

## Facility location

Where to open new facilities (maximal covering, set covering, p-median,
p-center), and supply against demand around each place (two-step
floating catchment area).

- [`locate_facilities()`](locate_facilities.md) : Choose where to open
  new facilities
- [`floating_catchment()`](floating_catchment.md) : Supply against
  demand around each place: the two-step floating catchment area
- [`distance_matrix()`](distance_matrix.md) : Straight-line distances
  between two sets of points
- [`allocate_budget()`](allocate_budget.md) : Share a budget of
  facilities among groups

## Demand on public transport

A table of demand loaded on the public transport network: passengers per
segment of each trip pattern, boardings, alightings and transfers per
stop, and totals per route.

- [`assign_demand()`](assign_demand.md) : Load a table of demand on the
  public transport network

## Public transport scenarios

A network with public transport changed (more or fewer departures, trips
removed, faster or slower running, new stops, new routes, trips sent
another way), to compare with the one it came from.

- [`apply_transit_scenario()`](apply_transit_scenario.md)
  [`transit_scenario_summary()`](apply_transit_scenario.md) : Apply a
  public transport scenario to a network
- [`scale_frequency()`](scale_frequency.md)
  [`remove_trips()`](scale_frequency.md)
  [`adjust_speed()`](scale_frequency.md) : Modifications of a public
  transport scenario
- [`add_route()`](add_route.md) [`add_stops()`](add_route.md)
  [`reroute()`](add_route.md) : New stops, new routes and trips sent
  another way

## Inspecting a network

Where points snap, the street and transit networks as `sf`, the dates
with service, and the errors gtfs-lib finds in the feeds.

- [`find_snap()`](find_snap.md) : Find snapped locations of input points
  on street network
- [`street_network_bbox()`](street_network_bbox.md) : Extract the
  geographic bounding box of the transport network
- [`street_network_to_sf()`](street_network_to_sf.md) : Extract
  OpenStreetMap network in sf format
- [`transit_network_to_sf()`](transit_network_to_sf.md) : Extract
  transit network in sf format
- [`transit_patterns()`](transit_patterns.md) : Trip patterns and
  timetables of the transit network
- [`transit_supply()`](transit_supply.md) : Supply of public transport
  by route and time band
- [`transit_vehicles()`](transit_vehicles.md) : Vehicles that run the
  trips of a date
- [`check_transit_availability()`](check_transit_availability.md) :
  Check transit service availability by date
- [`get_gtfs_errors()`](get_gtfs_errors.md) : Get GTFS errors
  encountered in network building

## The package

- [`peabiru`](peabiru-package.md)
  [`peabiru-package`](peabiru-package.md) : peabiru: multimodal routing
  on OpenStreetMap and GTFS networks
- [`core_version()`](core_version.md) : Version of the Rust routing core
