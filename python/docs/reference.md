# API reference

All functions are available at the top level of the package
(`import peabiru`).

## Networks

::: peabiru.build_network

::: peabiru.save_network

::: peabiru.load_network

::: peabiru.verify_network

::: peabiru.Network
    options:
      members:
        - info

## Routing

::: peabiru.travel_time_matrix

::: peabiru.accessibility

::: peabiru.expanded_travel_time_matrix

::: peabiru.arrival_travel_time_matrix

## Isochrones

::: peabiru.isochrone

## Itineraries

::: peabiru.detailed_itineraries

::: peabiru.driving_directions

::: peabiru.match_trace

::: peabiru.read_trace

## Fares

::: peabiru.setup_fare_structure

::: peabiru.read_fare_structure

::: peabiru.write_fare_structure

::: peabiru.pareto_frontier

## Trip options

A multi-criteria planner: every trip worth considering.

::: peabiru.trip_options

::: peabiru.TripOptions

## Facility location

Where to open facilities, and supply against demand around each place.

::: peabiru.locate_facilities

::: peabiru.FacilityLocation

::: peabiru.floating_catchment

::: peabiru.FloatingCatchment

::: peabiru.distance_matrix

::: peabiru.allocate_budget

::: peabiru.BudgetAllocation

## Inspecting a network

::: peabiru.find_snap

::: peabiru.street_network_bbox

::: peabiru.street_network_to_sf

::: peabiru.street_edges

::: peabiru.transit_network_to_sf

::: peabiru.transit_patterns

::: peabiru.transit_supply

::: peabiru.transit_vehicles

::: peabiru.check_transit_availability

::: peabiru.get_gtfs_errors

## Demand on public transport

::: peabiru.assign_demand
## Public transport scenarios

A network with the timetable changed, to compare with the one it came from.

::: peabiru.apply_transit_scenario

::: peabiru.transit_scenario_summary

::: peabiru.scale_frequency

::: peabiru.remove_trips

::: peabiru.adjust_speed

::: peabiru.add_stops

::: peabiru.add_route

::: peabiru.reroute

::: peabiru.TransitModification

## Sample data

::: peabiru.sample_data_path

::: peabiru.sample_points

## Other

::: peabiru.core_version

::: peabiru.UnsupportedError

::: peabiru.ExpectedWaitWarning

::: peabiru.SupplyDirectionWarning
