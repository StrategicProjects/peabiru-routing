"""peabiru: multimodal routing on OpenStreetMap and GTFS networks.

[`build_network()`][peabiru.build_network] builds a network from an
OpenStreetMap extract and GTFS feeds, which
[`save_network()`][peabiru.save_network] and
[`load_network()`][peabiru.load_network] keep in a file
([`verify_network()`][peabiru.verify_network] checks one);
[`travel_time_matrix()`][peabiru.travel_time_matrix],
[`accessibility()`][peabiru.accessibility], [`expanded_travel_time_matrix()`][peabiru.expanded_travel_time_matrix],
[`arrival_travel_time_matrix()`][peabiru.arrival_travel_time_matrix] and
[`isochrone()`][peabiru.isochrone] compute travel times
by walking, cycling, driving and public transport;
[`detailed_itineraries()`][peabiru.detailed_itineraries] gives the legs of each trip,
and [`driving_directions()`][peabiru.driving_directions] the maneuvers of a trip by car;
[`match_trace()`][peabiru.match_trace] finds the streets that lines and GPS traces,
which [`read_trace()`][peabiru.read_trace] reads, follow;
[`setup_fare_structure()`][peabiru.setup_fare_structure],
[`read_fare_structure()`][peabiru.read_fare_structure] and
[`write_fare_structure()`][peabiru.write_fare_structure] describe transit fares, which
the routing functions take, and [`pareto_frontier()`][peabiru.pareto_frontier] trades
travel time against fare;
[`find_snap()`][peabiru.find_snap], [`street_network_bbox()`][peabiru.street_network_bbox],
[`street_network_to_sf()`][peabiru.street_network_to_sf],
[`street_edges()`][peabiru.street_edges],
[`transit_network_to_sf()`][peabiru.transit_network_to_sf],
[`transit_patterns()`][peabiru.transit_patterns],
[`transit_supply()`][peabiru.transit_supply],
[`transit_vehicles()`][peabiru.transit_vehicles],
[`check_transit_availability()`][peabiru.check_transit_availability] and
[`get_gtfs_errors()`][peabiru.get_gtfs_errors] inspect a network;
[`assign_demand()`][peabiru.assign_demand] loads a table of demand on
public transport;
[`apply_transit_scenario()`][peabiru.apply_transit_scenario] gives a network
with the timetable changed ([`scale_frequency()`][peabiru.scale_frequency],
[`remove_trips()`][peabiru.remove_trips],
[`adjust_speed()`][peabiru.adjust_speed]) or with new stops, new routes and
trips sent another way ([`add_stops()`][peabiru.add_stops],
[`add_route()`][peabiru.add_route], [`reroute()`][peabiru.reroute]);
[`locate_facilities()`][peabiru.locate_facilities] chooses where to open
facilities and [`floating_catchment()`][peabiru.floating_catchment] compares
supply with demand around each place. The routing engine is
written in Rust; no Java is needed. A request peabiru does not support
is an error ([`UnsupportedError`][peabiru.UnsupportedError] for the few
options it refuses), never silently ignored.

The routing model follows Conveyal's R5 (see "Compared with r5r and r5py"
in the documentation); the R package of the same name has the same
functions and gives the same results.
"""

from ._checks import (
    ExpectedWaitWarning,
    SupplyDirectionWarning,
    UnsupportedError,
)
from ._data import sample_data_path, sample_points
from ._directions import driving_directions
from ._fares import (
    pareto_frontier,
    read_fare_structure,
    setup_fare_structure,
    write_fare_structure,
)
from ._isochrone import isochrone
from ._itinerary import detailed_itineraries
from ._location import (
    BudgetAllocation,
    allocate_budget,
    FacilityLocation,
    FloatingCatchment,
    distance_matrix,
    floating_catchment,
    locate_facilities,
)
from ._matching import match_trace, read_trace
from ._network import Network, build_network, load_network, save_network, verify_network
from ._options import TripOptions, trip_options
from ._network_tools import (
    check_transit_availability,
    find_snap,
    get_gtfs_errors,
    street_edges,
    street_network_bbox,
    street_network_to_sf,
    transit_network_to_sf,
    transit_patterns,
)
from ._supply import transit_supply, transit_vehicles
from ._demand import assign_demand
from ._transit_scenario import (
    TransitModification,
    add_route,
    add_stops,
    adjust_speed,
    apply_transit_scenario,
    remove_trips,
    reroute,
    scale_frequency,
    transit_scenario_summary,
)
from ._peabiru import __version__
from ._peabiru import core_version as _core_version
from ._routing import (
    accessibility,
    arrival_travel_time_matrix,
    expanded_travel_time_matrix,
    travel_time_matrix,
)


def core_version() -> str:
    """Version of the Rust routing core.

    Returns
    -------
    str
        The version of the ``peabiru-core`` crate this package was built
        against.

    Examples
    --------
    >>> import peabiru
    >>> peabiru.core_version() == peabiru.__version__
    True
    """
    return _core_version()


__all__ = [
    "FacilityLocation",
    "FloatingCatchment",
    "Network",
    "TripOptions",
    "ExpectedWaitWarning",
    "SupplyDirectionWarning",
    "UnsupportedError",
    "__version__",
    "accessibility",
    "arrival_travel_time_matrix",
    "build_network",
    "check_transit_availability",
    "core_version",
    "detailed_itineraries",
    "driving_directions",
    "expanded_travel_time_matrix",
    "find_snap",
    "allocate_budget",
    "assign_demand",
    "BudgetAllocation",
    "distance_matrix",
    "floating_catchment",
    "get_gtfs_errors",
    "isochrone",
    "load_network",
    "locate_facilities",
    "match_trace",
    "pareto_frontier",
    "read_fare_structure",
    "read_trace",
    "sample_data_path",
    "sample_points",
    "save_network",
    "setup_fare_structure",
    "street_edges",
    "street_network_bbox",
    "street_network_to_sf",
    "transit_network_to_sf",
    "transit_patterns",
    "transit_supply",
    "transit_vehicles",
    "travel_time_matrix",
    "trip_options",
    "verify_network",
    "write_fare_structure",
    "TransitModification",
    "add_route",
    "add_stops",
    "adjust_speed",
    "apply_transit_scenario",
    "remove_trips",
    "reroute",
    "scale_frequency",
    "transit_scenario_summary",
]
