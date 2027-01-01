"""detailed_itineraries(): the legs of each trip."""

from __future__ import annotations

import math
import os
import re
import warnings
from typing import Any, Optional, Sequence, Union

import numpy as np
import pandas as pd

from . import _peabiru
from ._scenario import scenario_spec
from ._assign import (
    Points,
    assign_avoid,
    assign_departure,
    assign_mode,
    assign_n_threads,
    assign_points_input,
    check_draws,
    check_max_lts,
    check_messages,
    check_output_dir,
    check_speed,
    check_transit_availability_on_date,
)
from ._checks import ExpectedWaitWarning, assert_count, assert_flag, core_errors, unsupported
from ._fares import fare_arg
from ._network import Network, assert_network
from ._routing import _f64, _i32, _street_limits, _strings

Number = Union[int, float]
PathArg = Union[str, "os.PathLike[str]"]


RIDE_COLUMNS = ["trip_id", "pattern", "direction_id", "board_stop_id", "alight_stop_id",
                "board_stop_sequence", "alight_stop_sequence"]


def _with_ride_details(legs: pd.DataFrame, ride: Optional[dict]) -> pd.DataFrame:
    """The legs with the columns of ``ride_details`` after ``route`` (and the
    columns of the road features): text of object dtype and nullable ``Int32``, missing on street legs. The two
    stop columns of ``osm_link_ids``, which they have too, are left out."""
    if ride is None:
        return legs
    legs = legs.drop(columns=[c for c in RIDE_COLUMNS if c in legs.columns])
    at = legs.columns.get_loc("not_avoided" if "not_avoided" in legs.columns else "route") + 1
    for k, c in enumerate(RIDE_COLUMNS):
        if c in ("trip_id", "board_stop_id", "alight_stop_id"):
            col: Any = _strings(np.array(ride[c], dtype=object))
        else:
            col = pd.array(ride[c], dtype="Int32")
        legs.insert(at + k, c, col)
    return legs


def _expand_od_pairs(o: Points, d: Points, all_to_all: Any) -> tuple:
    """The pairs to route: all to all, or row by row."""
    no, nd = len(o), len(d)
    if all_to_all or no == 1 or nd == 1:
        oi = np.repeat(np.arange(no), nd)
        di = np.tile(np.arange(nd), no)
        if not all_to_all and (no > 1 or nd > 1):
            warnings.warn(
                "'origins' was expanded to match the number of destinations."
                if no == 1
                else "'destinations' was expanded to match the number of origins.",
                stacklevel=3,
            )
    elif no != nd:
        raise ValueError(
            "When 'all_to_all' is False, 'origins' and 'destinations' must either "
            "have the same number of rows or one of them must have only one row."
        )
    else:
        oi = di = np.arange(no)
    pick = lambda p, i: Points(p.ids[i], p.lat[i], p.lon[i], p.df.iloc[i])  # noqa: E731
    return pick(o, oi), pick(d, di)


def detailed_itineraries(
    network: Network,
    origins: pd.DataFrame,
    destinations: pd.DataFrame,
    mode: Any = "WALK",
    mode_egress: str = "WALK",
    departure_datetime: Optional[Any] = None,
    time_window: Number = 10,
    suboptimal_minutes: Number = 0,
    max_walk_time: Number = math.inf,
    max_bike_time: Number = math.inf,
    max_car_time: Number = math.inf,
    max_trip_duration: Number = 120,
    walk_speed: float = 3.6,
    bike_speed: float = 12,
    max_rides: Number = 3,
    max_lts: Number = 2,
    shortest_path: bool = True,
    all_to_all: bool = False,
    fare_structure: Any = None,
    max_fare: Number = math.inf,
    new_carspeeds: Optional[Any] = None,
    carspeed_scale: float = 1,
    new_lts: Optional[Any] = None,
    n_threads: Optional[Number] = math.inf,
    verbose: bool = False,
    progress: bool = True,
    drop_geometry: bool = False,
    osm_link_ids: bool = False,
    output_dir: Optional[PathArg] = None,
    ride_details: bool = False,
    avoid: Optional[Union[str, Sequence[str]]] = None,
) -> Any:
    """Detailed itineraries between origin-destination pairs.

    The itinerary of each trip between pairs of origins and destinations:
    its legs (walking, cycling, driving and each ride), with their
    duration, waiting time, distance, route and line. Each pair gets the
    trip by the street mode alone and, with public transport, the fastest
    trip over the departure window (``shortest_path=True``: only the
    fastest of all is kept) or, with ``shortest_path=False``, the
    alternatives the multi-criteria router (McRAPTOR) finds, one per
    sequence of routes (more of them with ``suboptimal_minutes``).
    With a ``fare_structure``, the trips are routed with fares and get
    ``total_fare`` and ``cumulative_fare`` columns (see [Fares](fares.md)).

    A point away from the streets is reached on foot (at ``walk_speed``,
    whatever the mode) from where it meets the nearest street, at both
    ends of a trip: the duration and distance of the trip by the street
    mode alone count the walk from the origin to the street and from the
    street to the destination, so that on foot it takes the time of
    [`travel_time_matrix()`][peabiru.travel_time_matrix] (which gives whole
    minutes, rounded down); a public transport trip counts them in its
    first and last legs. The lines run along the streets. By car, the
    trip by the street mode alone takes the fastest route: the time of
    [`travel_time_matrix()`][peabiru.travel_time_matrix] but for the turn
    from the last street onto the destination's street segment, which the
    itinerary counts and the matrix does not (up to 1.5 minutes).
    Between two points on the same street segment the trip by the street
    mode goes straight along the segment when the mode may travel it in that
    direction and that is faster than going to an end of the segment and
    back (a bicycle is walked along a segment it may not ride), as the
    matrices do; its line is then the piece of the segment between the two
    points.

    On a network whose GTFS has frequency-based trips, public transport
    is routed with expected waits and no random draws, the result has an
    ``expected_wait`` column and the call warns once
    ([`ExpectedWaitWarning`][peabiru.ExpectedWaitWarning]); see the notes
    below. With ``mode_egress="CAR"``, a pair whose
    egress crosses a turn restriction with two or more via ways, which can
    be read in either order, gets the itineraries of a freshly built
    network routing that pair alone, with a warning; see [Detailed
    itineraries](itineraries.md).

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].
    origins, destinations : pandas.DataFrame
        Points with columns ``id``, ``lon`` and ``lat`` (WGS 84), or
        ``geopandas.GeoDataFrame`` of points in EPSG:4326 with an ``id``
        column. Paired row by row, unless ``all_to_all``; a single point is
        repeated to match the other.
    mode, mode_egress, departure_datetime, time_window, max_walk_time, max_bike_time, max_car_time, max_trip_duration, walk_speed, bike_speed, max_rides, max_lts, n_threads, verbose, progress
        As in [`travel_time_matrix()`][peabiru.travel_time_matrix].
    suboptimal_minutes : int, default 0
        With ``shortest_path=False``, how many minutes slower than the best
        a search branch may be and still be kept (more minutes, more
        itineraries); must be 0 with ``shortest_path=True``, with a
        ``fare_structure``, and with public transport on a network with
        frequency-based trips.
    shortest_path : bool, default True
        Whether to return only the fastest itinerary.
    all_to_all : bool, default False
        Whether to route from every origin to every destination.
    fare_structure : dict, optional
        A fare structure (see [`setup_fare_structure()`][peabiru.setup_fare_structure]).
    max_fare : float, default math.inf
        The highest fare of a trip; a finite value needs a ``fare_structure``.
    new_carspeeds, carspeed_scale, new_lts
        Scenarios of car speeds and levels of traffic stress, as in
        [`travel_time_matrix()`][peabiru.travel_time_matrix] (see
        [Scenarios](scenarios.md)).
    drop_geometry : bool, default False
        Whether to return a ``pandas.DataFrame`` without the lines.
    osm_link_ids : bool, default False
        Whether to add the columns ``osm_id_list`` (the OpenStreetMap way
        ids of a street leg's edges), ``edge_id_list`` (the indices of the
        street network's edges, as
        [`street_network_to_sf()`][peabiru.street_network_to_sf] numbers
        them), both as ``"[id1, id2, ...]"`` and ``"[]"`` for rides, and
        ``board_stop_id``, ``alight_stop_id`` (a ride's stops,
        ``"<feed>:<stop_id>"``; empty for street legs). Consecutive edges on a roundabout give only their first ids, and
        connectors none. [`street_edges()`][peabiru.street_edges] gives
        the names of the streets of an ``edge_id_list``. Needs
        ``drop_geometry=False``.
    output_dir : str or os.PathLike, optional
        An existing directory: instead of returning the result, write one
        CSV file per pair with itineraries,
        ``from_<origin id>_to_<destination id>.csv`` (the ``geometry``
        column, unless ``drop_geometry``, as WKT text), and return
        ``output_dir``. Pairs must then be unique, and ids cannot contain
        characters that file names do not allow.
    ride_details : bool, default False
        Whether to add, after ``route``, what each ride was made on:
        ``trip_id`` (the GTFS trip of the vehicle), ``pattern`` (its trip
        pattern, as [`transit_patterns()`][peabiru.transit_patterns]
        numbers them), ``direction_id`` (the trip's, 0 or 1),
        ``board_stop_id``, ``alight_stop_id`` (``"<feed>:<stop_id>"``, as
        in [`transit_network_to_sf()`][peabiru.transit_network_to_sf] and
        ``transit_patterns()``) and ``board_stop_sequence``,
        ``alight_stop_sequence`` (the positions of the two stops in the
        pattern, from 1). All are missing on street legs (``None`` in the
        text columns, ``<NA>`` in the others, which are ``Int32``), and
        ``direction_id`` when the trip has none. It needs no geometry (it
        works with ``drop_geometry=True`` and with ``output_dir``); with
        ``osm_link_ids=True`` as well the two stop columns appear once,
        with ``osm_id_list`` and ``edge_id_list`` after the seven.
    avoid : str or sequence of str, optional
        What the trips by car keep off: any of ``"toll"``, ``"ferry"`` and
        ``"unpaved"``; nothing by default. It needs ``mode="CAR"`` and a
        network built with ``build_network(road_features=True)``; anything else
        is an error (see the Notes).

    Returns
    -------
    geopandas.GeoDataFrame or pandas.DataFrame or str or os.PathLike
        One row per leg (``segment``) of each itinerary (``option``):
        ``from_id``, ``from_lat``, ``from_lon``, ``to_id``, ``to_lat``,
        ``to_lon``, ``option``, ``departure_time``, ``total_duration``
        (minutes), ``total_distance`` (metres), ``segment``, ``mode``,
        ``segment_duration``, ``wait`` (minutes), ``distance`` (metres),
        ``route`` and, unless ``drop_geometry``, ``geometry`` (shapely
        ``LineString`` in EPSG:4326); with a ``fare_structure``,
        ``total_fare`` after ``total_distance`` and ``cumulative_fare``
        after ``mode``; with public transport on a network with
        frequency-based trips, ``expected_wait`` (``bool``) after
        ``wait``; with ``osm_link_ids``, the four columns above at
        the end, before ``geometry``; with ``ride_details``, its seven
        columns after ``route``. On a network built with
        ``road_features=True``, four more columns after ``route``, before
        those: ``toll_distance``, ``ferry_distance`` and ``unpaved_distance``,
        the metres of the whole trip by car that have a toll, are on a ferry
        and are unpaved (``Int32``, missing for any other trip), and
        ``not_avoided``, what ``avoid`` asked for and could not be avoided, its
        names with ``;`` between them, as in ``"toll;ferry"``, and ``""`` when
        nothing was given up. Integer columns are ``int32``; text
        columns are of object dtype. With ``output_dir``, ``output_dir``
        itself.

    Notes
    -----
    With ``drop_geometry=True`` the result is a DataFrame.

    **Avoiding tolls, ferries and unpaved streets.** On a network built with
    ``build_network(road_features=True)``, ``avoid`` keeps the trips by car off any
    of ``"toll"``, ``"ferry"`` and ``"unpaved"``. It is a ban, however much
    longer the way is, with three exceptions:

    - the streets that the two points are on may have any of them;
    - a point may have nothing else around it, as a farm on an unpaved road
      has: the car then takes the fastest way out to the rest of the streets,
      and the ban holds from there on. The same goes, backwards, for a
      destination. Those ways take no ferry that is to be avoided;
    - when there is still no trip within the time limits, as few of them as
      possible are given up, tolls before ferries and ferries before unpaved
      streets. ``not_avoided`` says which.

    It goes with ``mode="CAR"`` alone: with another mode, or with public
    transport, it is an error.

    **Frequency-based trips.** On a network whose GTFS has frequency-based
    trips (``frequencies.txt``), public transport itineraries are routed
    by the search of [`trip_options()`][peabiru.trip_options], with
    expected waits and no random draws. A vehicle of a frequency-based
    trip is boarded at its expected time: a minute (the minimum time to
    board, as for any ride) plus half the headway after the traveller
    reaches the stop, or half a headway after the start of the period if
    that is later, as long as that is within the period. Where
    ``exact_times`` is 1 the departures are scheduled ones
    (``start_time``, ``start_time + headway_secs``, ... before
    ``end_time``), boarded as those of any scheduled trip. With
    ``shortest_path=True`` the itinerary is the fastest option of
    ``trip_options()`` on total time over the departure minutes of
    ``time_window`` (within ``max_fare`` with a ``fare_structure``); with
    ``shortest_path=False`` the alternatives are the trip by the street
    mode alone and the fastest trip of each departure minute (with a
    ``fare_structure``, the trips of each minute not dominated on time and
    fare), one per sequence of routes, and ``suboptimal_minutes`` must be
    0 (no trip slower than the best of its minute is kept). Turn
    restrictions are read as
    OpenStreetMap states them, so the car egress warning does not apply.
    The result is the same on every call and has one more column,
    ``expected_wait``, after ``wait``: ``True`` for a ride boarded at an
    expected time, whose ``wait`` is that expected wait and whose start
    is not a timetabled departure, ``False`` for every other leg. With
    ``ride_details``, the ``trip_id`` of such a ride is the trip of
    ``frequencies.txt`` that gives its times. The call warns once with
    [`ExpectedWaitWarning`][peabiru.ExpectedWaitWarning]. Itineraries
    without public transport are the same on any network and have no such
    column.

    A leg says where its ride boards and alights. The stops in between,
    and the time at each, come from joining the legs to the tables of
    [`transit_patterns()`][peabiru.transit_patterns]: with
    ``ride_details=True``, the rows of ``pattern_stops`` of the leg's
    ``pattern`` whose ``stop_sequence`` is from ``board_stop_sequence`` to
    ``alight_stop_sequence`` are the stops of the ride, in order, and the
    rows of ``stop_times`` of the same ``pattern``, ``trip_id`` and
    ``stop_sequence`` say when the vehicle is at each::

        legs = peabiru.detailed_itineraries(
            network, origins, destinations, mode=["WALK", "TRANSIT"],
            departure_datetime=departure, ride_details=True, drop_geometry=True,
        )
        tables = peabiru.transit_patterns(network, stop_times=True)
        rides = legs[legs["pattern"].notna()]
        # one row per stop of each ride, boarding and alighting stops included
        stops = rides.merge(tables["pattern_stops"], on="pattern")
        stops = stops[stops["stop_sequence"].between(
            stops["board_stop_sequence"], stops["alight_stop_sequence"])]
        # and when the vehicle is at each (seconds after midnight)
        stops = stops.merge(tables["stop_times"], on=["pattern", "trip_id", "stop_sequence"])

    Examples
    --------
    >>> import datetime as dt
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> points = peabiru.sample_points()
    >>> trips = peabiru.detailed_itineraries(
    ...     network, points.iloc[:3], points.iloc[3:6], mode="WALK",
    ...     departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    ...     drop_geometry=True, n_threads=2,
    ... )
    >>> list(trips.columns[:4])
    ['from_id', 'from_lat', 'from_lon', 'to_id']
    """
    assert_network(network)
    assert_flag(all_to_all, "all_to_all")
    o = assign_points_input(origins, "origins", unique_ids=bool(all_to_all))
    d = assign_points_input(destinations, "destinations", unique_ids=bool(all_to_all))
    o, d = _expand_od_pairs(o, d, all_to_all)
    if output_dir is not None:
        pairs = pd.DataFrame({"o": list(o.ids), "d": list(d.ids)})
        if pairs.duplicated().any():
            raise ValueError(
                "With 'output_dir', origin-destination pairs must be unique, because each "
                "pair is written to a file named 'from_<id>_to_<id>.csv'."
            )
        bad = sorted({i for i in list(o.ids) + list(d.ids) if re.search(r'[/\\:*?"<>|]', str(i))})
        if bad:
            raise ValueError(
                "With 'output_dir', ids cannot contain characters that are not allowed in "
                'file names (/ \\ : * ? " < > |). Invalid id(s): '
                + ", ".join(f'"{i}"' for i in bad) + "."
            )
    mode_list = assign_mode(mode, mode_egress)
    departure = assign_departure(departure_datetime, mode_list)
    # public transport on a network with frequency-based trips is routed
    # with expected waits (see "Frequency-based trips" in the guide)
    expected_waits = False
    if mode_list.transit:
        check_transit_availability_on_date(network, departure)
        expected_waits = bool(network.info()["frequencies"])
    lim = _street_limits(
        max_walk_time, max_bike_time, max_car_time, walk_speed, bike_speed,
        max_trip_duration, mode_list,
    )
    assert_flag(shortest_path, "shortest_path")
    assert_flag(drop_geometry, "drop_geometry")
    assert_flag(osm_link_ids, "osm_link_ids")
    assert_flag(ride_details, "ride_details")
    if drop_geometry and osm_link_ids:
        raise ValueError(
            "To set osm_link_ids to `True`, the parameter 'drop_geometry' must also be `False`"
        )
    time_window = assert_count(time_window, "time_window", positive=True)
    check_draws(1, time_window,
                mcraptor=mode_list.transit and not expected_waits
                and not (shortest_path and fare_structure is None))
    check_speed(walk_speed, "walk")
    check_speed(bike_speed, "bike")
    max_rides = assert_count(max_rides, "max_rides", positive=True)
    max_lts = check_max_lts(max_lts)
    threads = assign_n_threads(n_threads)
    check_messages(verbose, progress)
    fares = fare_arg(fare_structure, max_fare, network)
    out_dir = check_output_dir(output_dir)
    suboptimal_minutes = assert_count(suboptimal_minutes, "suboptimal_minutes")
    if fare_structure is not None and suboptimal_minutes > 0:
        raise ValueError(
            "Assertion on 'suboptimal_minutes' failed: Must be 0 when calculating fares "
            "with detailed_itineraries()."
        )
    if shortest_path and suboptimal_minutes > 0:
        raise ValueError(
            "Assertion on 'suboptimal_minutes' failed: Must be 0 when 'shortest_path' is True."
        )
    if expected_waits and suboptimal_minutes > 0:
        raise ValueError(
            "Assertion on 'suboptimal_minutes' failed: Must be 0 on a network with "
            "frequency-based trips, whose alternatives are the fastest trip of each "
            "departure minute (none slower is kept)."
        )
    avoided = assign_avoid(avoid, network, mode_list)
    scenario = scenario_spec(new_carspeeds, carspeed_scale, new_lts, network)
    if out_dir is None and not drop_geometry:
        try:
            import geopandas as gpd
            import shapely
        except ImportError as e:  # pragma: no cover - depends on the environment
            raise ImportError(
                "detailed_itineraries() with geometry needs geopandas (and shapely): "
                "pip install 'peabiru[geo]', or use drop_geometry=True"
            ) from e
    if out_dir is not None and (any(i is None for i in o.ids) or any(i is None for i in d.ids)):
        raise ValueError("With 'output_dir', the ids of 'origins' and 'destinations' cannot be missing.")

    with core_errors("detailed_itineraries"):
        r = _peabiru.itineraries(
            network._core, o.lat_bytes(), o.lon_bytes(), d.lat_bytes(), d.lon_bytes(),
            mode_list.direct_modes, mode_list.transit_mode, mode_list.egress_mode,
            departure.yyyymmdd, departure.seconds, time_window,
            lim["walk"], lim["bike"], lim["car"], lim["trip"],
            float(walk_speed), float(bike_speed), max_rides, max_lts,
            bool(shortest_path), threads, scenario, bool(drop_geometry), bool(osm_link_ids),
            None if out_dir is None else (out_dir, [str(i) for i in o.ids], [str(i) for i in d.ids]),
            suboptimal_minutes, fares, float(max_fare), bool(ride_details), avoided,
        )
    for w in r["warnings"]:
        warnings.warn(w, stacklevel=2)
    if r["expected_wait_note"] is not None:
        warnings.warn(r["expected_wait_note"], ExpectedWaitWarning, stacklevel=2)
    if out_dir is not None:
        return output_dir
    pair = _i32(r["pair"])
    df = pd.DataFrame({
        "from_id": _strings(o.ids[pair]),
        "from_lat": o.lat[pair],
        "from_lon": o.lon[pair],
        "to_id": _strings(d.ids[pair]),
        "to_lat": d.lat[pair],
        "to_lon": d.lon[pair],
        "option": _i32(r["option"]).copy(),
        "departure_time": _strings(np.array(r["departure_time"], dtype=object)),
        "total_duration": _f64(r["total_duration"]).copy(),
        "total_distance": _i32(r["total_distance"]).copy(),
        **({"total_fare": _f64(r["total_fare"]).copy()} if fares is not None else {}),
        "segment": _i32(r["segment"]).copy(),
        "mode": _strings(np.array(r["mode"], dtype=object)),
        **({"cumulative_fare": _f64(r["cumulative_fare"]).copy()} if fares is not None else {}),
        "segment_duration": _f64(r["segment_duration"]).copy(),
        "wait": _f64(r["wait"]).copy(),
        **({"expected_wait": np.array(r["expected_wait"], dtype=bool)}
           if "expected_wait" in r else {}),
        "distance": _i32(r["distance"]).copy(),
        "route": _strings(np.array(r["route"], dtype=object)),
        # on a network with road features
        **({
            **{c: pd.array(r[c], dtype="Int32")
               for c in ("toll_distance", "ferry_distance", "unpaved_distance")},
            "not_avoided": _strings(np.array(r["not_avoided"], dtype=object)),
        } if "not_avoided" in r else {}),
    })
    if osm_link_ids:
        for c in ["osm_id_list", "edge_id_list", "board_stop_id", "alight_stop_id"]:
            df[c] = _strings(np.array(r[c], dtype=object))
    df = _with_ride_details(df, r.get("ride"))
    if drop_geometry:
        return df
    n_points = _i32(r["n_points"])
    xy = np.column_stack([_f64(r["x"]), _f64(r["y"])])
    offsets = np.concatenate([[0], np.cumsum(n_points)])
    lines = [shapely.LineString(xy[offsets[k]:offsets[k + 1]]) for k in range(len(n_points))]
    return gpd.GeoDataFrame(df, geometry=gpd.GeoSeries(lines, crs="EPSG:4326"))
