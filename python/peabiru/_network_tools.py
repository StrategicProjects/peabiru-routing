"""Inspecting a network: find_snap(), street_network_bbox(),
street_network_to_sf(), street_edges(), transit_network_to_sf(), transit_patterns(),
check_transit_availability() and get_gtfs_errors()."""

from __future__ import annotations

import datetime as _dt
import os
import re
import warnings
from typing import Any, Dict, List, Optional, Sequence, Union

import numpy as np
import pandas as pd

from . import _checkmate as cm
from . import _peabiru
from ._assign import assign_points_input
from ._checks import (
    assert_flag, assert_integerish, assert_string, core_errors, fail_assert, is_number, scalar,
)
from ._network import Network, PathLike, assert_network
from ._routing import _f64, _i32, _strings

DateLike = Union[str, _dt.date]


def _geo() -> Any:
    try:
        import geopandas
        import shapely
    except ImportError as e:  # pragma: no cover - depends on the environment
        raise ImportError(
            "this function returns geometries and needs geopandas (and shapely): "
            "pip install 'peabiru[geo]'"
        ) from e
    return geopandas, shapely


def _bools(b: bytes) -> np.ndarray:
    return np.frombuffer(b, dtype=np.uint8).astype(bool)


def find_snap(
    network: Network,
    points: pd.DataFrame,
    radius: float = 1600,
    mode: str = "WALK",
) -> pd.DataFrame:
    """Find where points snap to the street network.

    Snapping is how routing places origins and destinations on the
    network. The nearest point of a street the mode may
    use is looked for first within 300 metres of the point and then, if
    there is none, within ``radius``. A point that does not snap is not
    routed. The street a point snaps to depends on the mode, since some
    streets cannot be used by some modes (a pedestrian street cannot be used
    to snap car trips).

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].
    points : pandas.DataFrame or geopandas.GeoDataFrame
        Points with ``id``, ``lon`` and ``lat`` columns, or a GeoDataFrame
        of points in EPSG:4326 with an ``id`` column.
    radius : float, default 1600
        The largest distance in metres within which to snap.
    mode : {"WALK", "BICYCLE", "CAR"}, default "WALK"
        The mode whose streets the points snap to.

    Returns
    -------
    pandas.DataFrame
        ``point_id``, ``lat`` and ``lon`` (the points), ``snap_lat`` and
        ``snap_lon`` (where they snap), ``distance`` (metres, haversine on
        a sphere of radius 6,367,450 m) and ``found``. Points that do not
        snap have NaN coordinates and distance and ``found`` False.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> snaps = peabiru.find_snap(network, peabiru.sample_points(), radius=2000)
    >>> bool(snaps["found"].all())
    True
    """
    assert_network(network)
    cm.cm_assert(cm.check_numeric(radius, lower=0, finite=True, max_len=1), "radius")
    modes = ["WALK", "BICYCLE", "CAR"]
    cm.cm_assert_and("mode", cm.check_string(mode), lambda: cm.check_names(mode, subset_of=modes))
    mode = str(scalar(mode))
    p_ = cm.Vec(radius)
    if len(p_) == 0:
        # a zero-length radius is no radius
        raise ValueError("'radius' must be a single number.")
    if p_.type == "missing":
        # checkmate lets NA through and R5 then snaps nothing
        radius = 0.0
    radius = float(scalar(radius))
    p = assign_points_input(points, "points")
    with core_errors("find_snap"):
        r = _peabiru.find_snap(network._core, p.lat_bytes(), p.lon_bytes(), radius, mode)
    return pd.DataFrame({
        "point_id": _strings(p.ids),
        "lat": p.lat,
        "lon": p.lon,
        "snap_lat": _f64(r["snap_lat"]).copy(),
        "snap_lon": _f64(r["snap_lon"]).copy(),
        "distance": _f64(r["distance"]).copy(),
        "found": _bools(r["found"]),
    })


def street_network_bbox(network: Network, output: str = "polygon") -> Any:
    """The bounding box of the street network.

    The envelope of the street layer, which covers every OpenStreetMap node of
    the ways streets were made from (it can be a little larger than the box of
    the edges of [`street_network_to_sf()`][peabiru.street_network_to_sf]). The
    ferries of a network built with ``road_features=True`` are left out of it,
    and may go beyond it.

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].
    output : {"polygon", "bbox", "vector"}, default "polygon"
        The form of the result.

    Returns
    -------
    geopandas.GeoSeries, tuple or dict
        ``"polygon"``: a GeoSeries with the box as one polygon, in
        EPSG:4326 (needs geopandas). ``"bbox"``: the tuple ``(xmin, ymin,
        xmax, ymax)``, as shapely's ``bounds``. ``"vector"``: a dict with
        the keys ``xmin``, ``ymin``, ``xmax`` and ``ymax``.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> sorted(peabiru.street_network_bbox(network, "vector"))
    ['xmax', 'xmin', 'ymax', 'ymin']
    """
    assert_network(network)
    choices = ["polygon", "bbox", "vector"]
    if output not in choices:
        raise ValueError(
            "'arg' should be one of " + ", ".join(f'"{c}"' for c in choices)
        )
    xmin, ymin, xmax, ymax = _peabiru.street_bbox(network._core)
    if output == "vector":
        return {"xmin": xmin, "ymin": ymin, "xmax": xmax, "ymax": ymax}
    if output == "bbox":
        return (xmin, ymin, xmax, ymax)
    gpd, shapely = _geo()
    return gpd.GeoSeries([shapely.box(xmin, ymin, xmax, ymax)], crs="EPSG:4326")


def _lines(shapely: Any, n_points: np.ndarray, x: np.ndarray, y: np.ndarray) -> List[Any]:
    ends = np.cumsum(n_points)
    starts = ends - n_points
    xy = np.column_stack([x, y])
    # GEOS (shapely) has no line of one point: a Point keeps its position
    return [
        shapely.LineString(xy[s:e])
        if e - s > 1
        else (shapely.Point(xy[s]) if e > s else shapely.LineString())
        for s, e in zip(starts, ends)
    ]


def street_network_to_sf(network: Network) -> Dict[str, Any]:
    """The street network as GeoDataFrames.

    The vertices at the ends of street edges and every directed street edge
    (the connectors of transit stops and park-and-rides left out), in the
    order they have in the network.

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].

    Returns
    -------
    dict
        ``"vertices"``: a GeoDataFrame of points with ``index``,
        ``park_and_ride``, ``bike_sharing`` and ``geometry``. ``"edges"``: a
        GeoDataFrame of lines with ``edge_index``, ``osm_id``,
        ``from_vertex``, ``to_vertex``, ``street_class``, ``length``
        (metres), ``walk``, ``car``, ``car_speed`` (km/h), ``bicycle``,
        ``bicycle_lts`` and ``geometry``. Both in EPSG:4326; needs
        geopandas.

    Notes
    -----
    ``osm_id`` is ``int64``.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> streets = peabiru.street_network_to_sf(network)
    >>> list(streets["edges"].columns[:4])
    ['edge_index', 'osm_id', 'from_vertex', 'to_vertex']
    """
    assert_network(network)
    gpd, shapely = _geo()
    v = _peabiru.street_vertices(network._core)
    vertices = gpd.GeoDataFrame(
        pd.DataFrame({
            "index": _i32(v["index"]).copy(),
            "park_and_ride": _bools(v["park_and_ride"]),
            "bike_sharing": _bools(v["bike_sharing"]),
        }),
        geometry=gpd.GeoSeries(shapely.points(_f64(v["lon"]), _f64(v["lat"])), crs="EPSG:4326"),
    )
    e = _peabiru.street_edges(network._core)
    edges = gpd.GeoDataFrame(
        pd.DataFrame({
            "edge_index": _i32(e["edge_index"]).copy(),
            "osm_id": _f64(e["osm_id"]).astype(np.int64),
            "from_vertex": _i32(e["from_vertex"]).copy(),
            "to_vertex": _i32(e["to_vertex"]).copy(),
            "street_class": _strings(np.array(e["street_class"], dtype=object)),
            "length": _f64(e["length"]).copy(),
            "walk": _i32(e["walk"]).astype(bool),
            "car": _i32(e["car"]).astype(bool),
            "car_speed": _f64(e["car_speed"]).copy(),
            "bicycle": _i32(e["bicycle"]).astype(bool),
            "bicycle_lts": _i32(e["bicycle_lts"]).copy(),
        }),
        geometry=gpd.GeoSeries(
            _lines(shapely, _i32(e["n_points"]), _f64(e["x"]), _f64(e["y"])), crs="EPSG:4326"
        ),
    )
    return {"vertices": vertices, "edges": edges}


_EDGE_ID_LIST = re.compile(r"\s*\[\s*([0-9]+(\s*,\s*[0-9]+)*)?\s*\]\s*")


def _edge_ids(edge_ids: Any) -> List[int]:
    """The ids of street_edges(): whole numbers, or one text as the column
    ``edge_id_list`` of an itinerary holds (``"[12, 14, 20]"``, ``"[]"``)."""
    v = cm.Vec(edge_ids)
    if v.type == "character":
        # the text may come as the column does, in a list or Series of one
        edge_ids = v.values[0] if len(v) == 1 else edge_ids
        assert_string(edge_ids, "edge_ids")
        text = str(scalar(edge_ids))
        if not _EDGE_ID_LIST.fullmatch(text):
            fail_assert(
                "edge_ids",
                "Must be whole numbers, or one string of them as in the column "
                f"'edge_id_list' (\"[12, 14, 20]\"), not \"{text}\"",
            )
        edge_ids = [int(i) for i in re.findall("[0-9]+", text)]
    # no network has edges past 32 bits, and the extension takes no more
    return assert_integerish(edge_ids, "edge_ids", lower=0, upper=2**31 - 1) or []


def street_edges(network: Network, edge_ids: Union[str, Sequence[int]]) -> pd.DataFrame:
    """Names and attributes of street edges.

    The name, number, destination, class and length of given edges of the
    street network, one row each: what a driving instruction says of the
    streets of an itinerary, whose edges
    [`detailed_itineraries()`][peabiru.detailed_itineraries] and
    [`trip_options()`][peabiru.trip_options] list with
    ``osm_link_ids=True``.

    The columns from ``name`` to ``highway``, and ``ramp``, come from the
    tags of the OpenStreetMap ways, which a network keeps only when it is
    built with ``build_network(street_names=True)``. On any other network
    they are ``None``, and ``ramp`` is False, whatever the street, with a
    ``UserWarning``; the other columns are the same either way.
    ``network.info()["street_names"]`` says whether a network has them.

    The columns from ``surface`` to ``unpaved`` are there only on a network
    built with ``build_network(road_features=True)``.

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].
    edge_ids : sequence of int, or str
        The edges: whole numbers from 0, as in the column ``edge_index`` of
        [`street_network_to_sf()`][peabiru.street_network_to_sf], or one
        element of the column ``edge_id_list`` of an itinerary, a string
        such as ``"[12, 14, 20]"``. An id that is not an edge of the
        network is an error.

    Returns
    -------
    pandas.DataFrame
        One row per id, in the order given (an edge given twice has two
        rows), with the columns:

        - ``edge_id``: the edge, as asked for (``int32``);
        - ``osm_id``: the OpenStreetMap way it was made from (``int64``);
          negative for the connectors of transit stops and park-and-rides,
          which are made from no way;
        - ``name``: the name of the street;
        - ``ref``: the number of the road (``"BR-101"``);
        - ``destination``: where the edge leads, as signposted: the way's
          ``destination:forward`` or ``destination:backward``, whichever is
          that of the edge's direction, or its ``destination`` when cars
          may take the way in one direction only, for the edge of that
          direction. Several places are separated by semicolons, as they
          are tagged;
        - ``destination_ref``: the numbers of the roads the edge leads to
          (``destination:ref``, by the same rule);
        - ``junction_ref``: the number of the exit (``junction:ref``);
        - ``highway``: the way's ``highway`` tag (``"trunk"``,
          ``"motorway_link"``, ``"residential"``), finer than ``class``;
        - ``class``: ``"MOTORWAY"``, ``"PRIMARY"``, ``"SECONDARY"``,
          ``"TERTIARY"`` or ``"OTHER"``, the ``street_class`` of
          ``street_network_to_sf()`` (ramps and trunk roads are
          ``"OTHER"``);
        - ``roundabout``: whether the way is a roundabout;
        - ``ramp``: whether the way is a ramp (a ``highway`` that ends in
          ``_link``);
        - ``length_m``: the length of the edge in metres;
        - ``surface``, only on a network built with ``road_features=True``,
          as the three below: what the street is made of, by its ``surface``
          tag (the worst of several values) or, without one, its
          ``tracktype``: from the best to the worst ``"paved"``,
          ``"rough_paved"``, ``"cobble"``, ``"compacted"``, ``"gravel"``,
          ``"earth"`` or ``"soft"``, the names of the ``surface_speeds`` of
          [`build_network()`][peabiru.build_network]. ``None`` where the
          tags do not say it, and for ferries and connectors;
        - ``toll``, ``ferry``, ``unpaved``: whether the street has a toll, is
          a ferry and is unpaved, which the argument ``avoid`` of
          [`driving_directions()`][peabiru.driving_directions] goes by. A
          street is unpaved when its ``surface`` is ``"compacted"`` or worse
          and also, with a ``surface`` of ``None``, when it was taken for
          unpaved by its class and the streets around it (the Notes of
          [`build_network()`][peabiru.build_network] have the rule).

        Text columns are of object dtype, ``None`` where the way does not
        have the tag.

    Raises
    ------
    ValueError
        When an id is not an edge of the network.

    Notes
    -----
    An itinerary lists the edges it starts and ends on, which it travels
    only in part, and of a roundabout the first edge travelled alone, so
    the lengths given here do not add up to its distance.

    The ids are those of this network. One built from other data, or a
    scenario that adds stops to this one
    ([`apply_transit_scenario()`][peabiru.apply_transit_scenario]), numbers
    its edges its own way: give the edges of an itinerary to the network
    that routed it.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(
    ...     peabiru.sample_data_path(), n_threads=2, street_names=True)
    >>> streets = peabiru.street_edges(network, "[2, 10, 11]")
    >>> streets["edge_id"].tolist(), streets["roundabout"].tolist()
    ([2, 10, 11], [False, False, False])
    """
    assert_network(network)
    ids = _edge_ids(edge_ids)
    with core_errors("street_edges"):
        r = _peabiru.street_edge_attributes(network._core, ids)
    if not network._core.info()["street_names"]:
        warnings.warn(
            "The network was built without street names: the columns 'name' to 'highway' "
            "are None and 'ramp' is False whatever the street. Build it with "
            "build_network(street_names=True).",
            stacklevel=2,
        )

    def text(name: str) -> Any:
        return _strings(np.array(r[name], dtype=object))

    return pd.DataFrame({
        "edge_id": _i32(r["edge_id"]).copy(),
        "osm_id": np.frombuffer(r["osm_id"], dtype=np.int64).copy(),
        "name": text("name"),
        "ref": text("ref"),
        "destination": text("destination"),
        "destination_ref": text("destination_ref"),
        "junction_ref": text("junction_ref"),
        "highway": text("highway"),
        "class": text("class"),
        "roundabout": _bools(r["roundabout"]),
        "ramp": _bools(r["ramp"]),
        "length_m": _f64(r["length_m"]).copy(),
        # on a network with road features
        **({
            "surface": text("surface"),
            "toll": _bools(r["toll"]),
            "ferry": _bools(r["ferry"]),
            "unpaved": _bools(r["unpaved"]),
        } if "surface" in r else {}),
    })


def transit_network_to_sf(network: Network) -> Dict[str, Any]:
    """The public transport network as GeoDataFrames.

    The stops and the routes of the public transport layer. There is one
    route row per trip pattern (the trips of a route with the same stops),
    so the same route can appear more than once; its line is the GTFS shape
    of the first trip of the pattern or, without one, the positions of its
    stops. A stop not linked to the street network (outside the area of the
    ``.pbf``, for instance) has an empty point, and a pattern with no line
    is left out; invalid lines are repaired with ``shapely.make_valid()``,
    and a line of a single point (a pattern with one linked stop) is a
    ``Point``. Positions of stops are those of their vertices in the street
    network (the coordinates rounded down to 1e-7 degrees).

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].

    Returns
    -------
    dict
        ``"stops"``: a GeoDataFrame of points with ``stop_index``,
        ``stop_id`` (prefixed by the feed id), ``stop_name`` (None when
        blank), ``linked_to_street`` and ``geometry``. ``"routes"``: a
        GeoDataFrame of lines with ``agency_id``, ``agency_name``,
        ``route_id``, ``long_name``, ``short_name``, ``mode`` and
        ``geometry``. Both in EPSG:4326; needs geopandas.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> transit = peabiru.transit_network_to_sf(network)
    >>> sorted(transit)
    ['routes', 'stops']
    """
    assert_network(network)
    gpd, shapely = _geo()
    with core_errors("transit_network_to_sf"):
        r = _peabiru.transit_routes(network._core)
    lines = _lines(shapely, _i32(r["n_points"]), _f64(r["x"]), _f64(r["y"]))
    routes = gpd.GeoDataFrame(
        pd.DataFrame({
            "agency_id": _strings(np.array(r["agency_id"], dtype=object)),
            "agency_name": _strings(np.array(r["agency_name"], dtype=object)),
            "route_id": _strings(np.array(r["route_id"], dtype=object)),
            "long_name": _strings(np.array(r["long_name"], dtype=object)),
            "short_name": _strings(np.array(r["short_name"], dtype=object)),
            "mode": _strings(np.array(r["mode"], dtype=object)),
        }),
        geometry=gpd.GeoSeries(lines, crs="EPSG:4326"),
    )
    if len(routes) and not routes.geometry.is_valid.all():
        routes = routes.set_geometry(routes.geometry.make_valid())
    routes = routes[~routes.geometry.is_empty].reset_index(drop=True)
    s = _peabiru.transit_stops(network._core)
    stops = gpd.GeoDataFrame(
        pd.DataFrame({
            "stop_index": _i32(s["stop_index"]).copy(),
            "stop_id": _strings(np.array(s["stop_id"], dtype=object)),
            "stop_name": _strings(np.array(s["stop_name"], dtype=object)),
            "linked_to_street": _bools(s["linked_to_street"]),
        }),
        geometry=gpd.GeoSeries(_points_or_empty(shapely, _f64(s["lon"]), _f64(s["lat"])), crs="EPSG:4326"),
    )
    return {"stops": stops, "routes": routes}


def transit_patterns(network: Network, stop_times: bool = False) -> Dict[str, pd.DataFrame]:
    """Trip patterns and timetables of the transit network, as tables.

    The public transport of a network: its trip patterns, the stops of
    each, its trips, the periods of its frequency trips and, if asked, the
    times of every trip at every stop.
    A *trip pattern* is the trips of one route that call at the same stops
    in the same order with the same boarding and alighting rules; it is
    what the routing functions ride, and what a ride of an itinerary names
    with ``ride_details=True`` (see
    [`detailed_itineraries()`][peabiru.detailed_itineraries]). The tables
    are the timetable the network routes on, so they answer questions
    about the supply (headways, cycle times, which routes serve a stop)
    without reading the GTFS a second time, and they give the stops a ride
    passes between boarding and alighting.

    Trips left out when the network was built (without stop times, or
    with times that go backwards, for instance) and on-demand trips are
    not in the tables, and a stop time without a time has the one the
    routing functions use (interpolated between the timed stops).

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].
    stop_times : bool, default False
        Whether to add the table ``"stop_times"``, one row per trip and
        stop (large: on a metropolitan network, millions of rows).

    Returns
    -------
    dict
        Tables (``pandas.DataFrame``) by name:

        - ``"patterns"``, one row per trip pattern: ``pattern`` (its
          number, from 0: the patterns are numbered as the network holds
          them, like ``stop_index`` in
          [`transit_network_to_sf()`][peabiru.transit_network_to_sf]),
          ``route_id`` (as in the feed), ``direction_id`` (the GTFS
          ``direction_id`` of its trips, 0 or 1; missing when they have
          none or do not agree), ``mode`` (as the rides of itineraries
          name it: ``"BUS"``, ``"RAIL"``, ``"SUBWAY"``, ...), ``n_stops``,
          ``n_trips`` and ``shape_id`` (the GTFS shape its rides are drawn
          along, ``None`` without one).
        - ``"pattern_stops"``, one row per stop of each pattern, in order:
          ``pattern``, ``stop_sequence`` (the position of the stop in the
          pattern, from 1; it is not the ``stop_sequence`` of the feed,
          whose numbers can differ between the trips of a pattern),
          ``stop_id`` (``"<feed>:<stop_id>"``, as in
          ``transit_network_to_sf()`` and in the ``board_stop_id`` of
          itineraries), ``pickup`` and ``dropoff`` (whether vehicles can be
          boarded and left there) and ``shape_dist`` (metres from the first
          stop of the pattern along the line itineraries draw for its
          rides, so that the difference between two stops is the
          ``distance`` of a ride between them, before rounding; NaN for
          the stops of a pattern whose line cannot be drawn, such as one
          without a shape with a stop that is not linked to the streets).
        - ``"trips"``, one row per trip, by pattern and first departure:
          ``trip_id`` (as in the feed; with feeds that share trip ids, a
          trip is named by ``pattern`` and ``trip_id`` together),
          ``pattern``, ``service_id``, ``direction_id``,
          ``first_departure`` and ``last_arrival`` (seconds after midnight
          of the service day, above 86400 past midnight) and ``frequency``
          (True for a trip of ``frequencies.txt``, whose times are a
          template counted from the start of each vehicle).
        - ``"frequencies"``, one row per period of each frequency trip (the
          rows of ``frequencies.txt`` the network routes on), in the order
          of ``"trips"`` and then by start; without rows when the feeds
          have none: ``trip_id``, ``pattern``, ``start`` and ``end``
          (seconds after midnight: a vehicle leaves the first stop at
          ``start`` and every ``headway`` after it, before ``end``),
          ``headway`` (seconds) and ``exact_times`` (True when the feed
          fixes those times, GTFS ``exact_times=1``; False when it only
          gives the headway).
        - ``"stop_times"`` (with ``stop_times=True``), one row per trip and
          stop: ``trip_id``, ``pattern``, ``stop_sequence`` (as in
          ``"pattern_stops"``), ``arrival`` and ``departure`` (seconds, as
          in ``"trips"``).

        Integer columns are ``int32`` (``direction_id``, which can be
        missing, is the nullable ``Int32``); text columns are of object
        dtype. A network without public transport gives tables without
        rows.

    Notes
    -----
    With ``ride_details=True``, each ride of ``detailed_itineraries()``
    and of [`trip_options()`][peabiru.trip_options] has ``pattern``,
    ``trip_id``, ``board_stop_sequence`` and ``alight_stop_sequence``. The
    stops of the ride are the rows of ``pattern_stops`` of that pattern
    from one sequence to the other, and their times those of
    ``stop_times`` for the same ``pattern`` and ``trip_id``::

        tables = peabiru.transit_patterns(network, stop_times=True)
        rides = legs[legs["pattern"].notna()]
        stops = rides.merge(tables["pattern_stops"], on="pattern")
        stops = stops[stops["stop_sequence"].between(
            stops["board_stop_sequence"], stops["alight_stop_sequence"])]
        stops = stops.merge(tables["stop_times"], on=["pattern", "trip_id", "stop_sequence"])

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> tables = peabiru.transit_patterns(network)
    >>> list(tables)
    ['patterns', 'pattern_stops', 'trips', 'frequencies']
    >>> list(tables["pattern_stops"].columns)
    ['pattern', 'stop_sequence', 'stop_id', 'pickup', 'dropoff', 'shape_dist']
    """
    assert_network(network)
    assert_flag(stop_times, "stop_times")
    with core_errors("transit_patterns"):
        r = _peabiru.transit_patterns(network._core, bool(stop_times))

    def text(v: list) -> Any:
        return _strings(np.array(v, dtype=object))

    def nullable(v: list) -> Any:
        return pd.array(v, dtype="Int32")

    p, s, t, f = r["patterns"], r["pattern_stops"], r["trips"], r["frequencies"]
    out = {
        "patterns": pd.DataFrame({
            "pattern": _i32(p["pattern"]).copy(),
            "route_id": text(p["route_id"]),
            "direction_id": nullable(p["direction_id"]),
            "mode": text(p["mode"]),
            "n_stops": _i32(p["n_stops"]).copy(),
            "n_trips": _i32(p["n_trips"]).copy(),
            "shape_id": text(p["shape_id"]),
        }),
        "pattern_stops": pd.DataFrame({
            "pattern": _i32(s["pattern"]).copy(),
            "stop_sequence": _i32(s["stop_sequence"]).copy(),
            "stop_id": text(s["stop_id"]),
            "pickup": _bools(s["pickup"]),
            "dropoff": _bools(s["dropoff"]),
            "shape_dist": _f64(s["shape_dist"]).copy(),
        }),
        "trips": pd.DataFrame({
            "trip_id": text(t["trip_id"]),
            "pattern": _i32(t["pattern"]).copy(),
            "service_id": text(t["service_id"]),
            "direction_id": nullable(t["direction_id"]),
            "first_departure": _i32(t["first_departure"]).copy(),
            "last_arrival": _i32(t["last_arrival"]).copy(),
            "frequency": _bools(t["frequency"]),
        }),
        "frequencies": pd.DataFrame({
            "trip_id": text(f["trip_id"]),
            "pattern": _i32(f["pattern"]).copy(),
            "start": _i32(f["start"]).copy(),
            "end": _i32(f["end"]).copy(),
            "headway": _i32(f["headway"]).copy(),
            "exact_times": _bools(f["exact_times"]),
        }),
    }
    if stop_times:
        st = r["stop_times"]
        out["stop_times"] = pd.DataFrame({
            "trip_id": text(st["trip_id"]),
            "pattern": _i32(st["pattern"]).copy(),
            "stop_sequence": _i32(st["stop_sequence"]).copy(),
            "arrival": _i32(st["arrival"]).copy(),
            "departure": _i32(st["departure"]).copy(),
        })
    return out


def _points_or_empty(shapely: Any, x: np.ndarray, y: np.ndarray) -> Any:
    """Points, empty where a coordinate is NaN (sf's POINT EMPTY)."""
    pts = shapely.points(x, y)
    pts[np.isnan(x) | np.isnan(y)] = shapely.Point()
    return pts


_ISO = re.compile(r"^\d{4}-\d{2}-\d{2}$")


def _parse_dates(x: Any, arg: str) -> List[_dt.date]:
    """The dates of an argument: ``"YYYY-MM-DD"`` strings or dates (a
    datetime counts as its date)."""
    v = cm.Vec(x)
    # strings and dates, mixed as Python lists may mix them
    if v.type not in ("character", "Date", "POSIXct") and not (
        v.type == "list" and all(isinstance(d, (str, _dt.date)) for d in v.values)
    ):
        raise TypeError(f"'{arg}' must be a vector of character strings or Date objects.")
    texts = [d for d in v.values if isinstance(d, str)]
    if not all(_ISO.match(d) for d in texts):
        raise ValueError(
            f"Invalid date format found in '{arg}'. Please use the strict \"'YYYY-MM-DD'\" "
            "format for all date strings."
        )
    out: List[_dt.date] = []
    for d in v.values:
        if isinstance(d, _dt.date):
            out.append(d.date() if isinstance(d, _dt.datetime) else d)
            continue
        try:
            out.append(_dt.date.fromisoformat(d))
        except ValueError:
            raise ValueError(
                f"Could not parse all values in '{arg}'. One or more dates are "
                "logically invalid (e.g., '2025-02-29')."
            ) from None
    return out


def check_transit_availability(
    network: Network,
    dates: Optional[Union[DateLike, Sequence[DateLike]]] = None,
    start_date: Optional[DateLike] = None,
    end_date: Optional[DateLike] = None,
) -> pd.DataFrame:
    """Check public transport service availability by date.

    Counts the services in the network's GTFS feeds that are active on given dates, and their
    proportion of all services. Public transport routing only finds trips on
    dates when services run.

    With no date argument, the dates with an active service used by some
    trip (frequency-based trips included) are discovered from the network:
    every day of each such service's calendar on which it runs, and the
    dates its calendar exceptions add. Otherwise give either ``dates`` or
    both ``start_date`` and ``end_date`` (a continuous range), not both.
    ``total_services`` counts every service, used by trips or not.

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].
    dates : str, datetime.date or a sequence of them, optional
        Dates to check, as ``"YYYY-MM-DD"`` strings or dates.
    start_date, end_date : str or datetime.date, optional
        The first and the last date of a range to check.

    Returns
    -------
    pandas.DataFrame
        ``date`` (datetime64), ``total_services``, ``active_services`` and
        ``pct_active`` (the proportion of active services). Discovered dates
        are ascending; with none, the table has no rows.

    Notes
    -----
    ``date`` is ``datetime64``.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> peabiru.check_transit_availability(network, dates=["2019-05-13"])
            date  total_services  active_services  pct_active
    0 2019-05-13               6                3         0.5
    """
    assert_network(network)
    vector = dates is not None and start_date is None and end_date is None
    range_ = dates is None and start_date is not None and end_date is not None
    discover = dates is None and start_date is None and end_date is None
    if not (discover or vector or range_):
        raise ValueError(
            "Incorrect date arguments provided. Omit all date arguments for discovery, "
            "or use one of these methods: Use the 'dates' argument to provide a vector "
            "of specific dates. Use both 'start_date' and 'end_date' to provide a "
            "continuous date range. You cannot mix these methods or provide an "
            "incomplete date range."
        )
    if discover:
        with core_errors("check_transit_availability"):
            found = _peabiru.transit_service_dates(network._core)
        days = [_dt.date(d // 10000, d // 100 % 100, d % 100) for d in found]
    elif vector:
        days = _parse_dates(dates, "dates")
    else:
        start = _parse_dates(start_date, "start_date")
        end = _parse_dates(end_date, "end_date")
        if any(cm.single(cm.Vec(d)) is not True for d in (start_date, end_date)):
            raise ValueError("`start_date` and `end_date` must each be a single date.")
        if start[0] > end[0]:
            raise ValueError("`start_date` must be before or the same as `end_date`.")
        n = (end[0] - start[0]).days + 1
        days = [start[0] + _dt.timedelta(days=k) for k in range(n)]
    counts = [
        network._core.transit_availability(d.year * 10000 + d.month * 100 + d.day)
        for d in days
    ]
    total = np.array([c[0] for c in counts], dtype=np.int32)
    active = np.array([c[1] for c in counts], dtype=np.int32)
    with np.errstate(divide="ignore", invalid="ignore"):
        pct = np.where(total == 0, 0.0, active / np.maximum(total, 1))
    return pd.DataFrame({
        "date": pd.to_datetime(pd.Series([d.isoformat() for d in days], dtype=object)),
        "total_services": total,
        "active_services": active,
        "pct_active": pct.astype(np.float64),
    })


def get_gtfs_errors(network: Union[Network, PathLike]) -> pd.DataFrame:
    """The errors gtfs-lib reports in the network's GTFS feeds.

    The errors that the validator gtfs-lib (Conveyal) reports when it
    reads the feeds, with every check of gtfs-lib's table loaders and of its
    post-load validation. [`build_network()`][peabiru.build_network] refuses
    feeds with errors of priority ``"HIGH"``; this function lists them, from
    the files a network was built from or from the ``.zip`` files of a
    directory (so it also works on feeds that cannot be built). The feeds
    are read again on each call; the rows are listed feed by feed, in the
    order gtfs-lib finds them.

    A feed on which gtfs-lib fails instead of listing errors (a date that
    is not ``YYYYMMDD``, a frequency of a trip that does not exist, a
    service or fare without an id, the first or last stop of a trip without
    a name) raises ``RuntimeError`` naming the cause, and so does a
    ``locations.geojson`` of GTFS-Flex zones that is not in UTF-8. GTFS-Flex
    zones and location groups are read as gtfs-lib reads them, for its
    errors; on-demand trips are not routed.

    Parameters
    ----------
    network : Network, str or os.PathLike
        A network built with [`build_network()`][peabiru.build_network], or
        a directory with GTFS feeds (``.zip``).

    Returns
    -------
    pandas.DataFrame
        ``file`` (the table, without ``.txt``), ``line`` (the record, the
        header being line 1; 0 for a whole table), ``type`` (gtfs-lib's
        error class), ``field`` and ``id`` (None when the error has none)
        and ``priority`` (``"HIGH"``, ``"MEDIUM"``, ``"LOW"`` or
        ``"UNKNOWN"``).

    Notes
    -----
    The feeds are read again at each call, and the rows are listed feed by
    feed in the order the errors are found, the same in every run. A
    directory that does not exist is an error.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> errors = peabiru.get_gtfs_errors(network)
    >>> sorted(set(errors["type"]))
    ['DuplicateKeyError']
    """
    if isinstance(network, Network):
        paths = _peabiru.feed_paths(network._core)
    elif isinstance(network, (str, os.PathLike)):
        d = os.path.realpath(os.path.expanduser(os.fspath(network)))
        if not os.path.isdir(d):
            raise ValueError(f"Directory '{os.fspath(network)}' does not exist.")
        paths = _peabiru.gtfs_files(d)
    else:
        raise TypeError(
            "Assertion on 'network' failed: Must be a 'peabiru.Network' or a path."
        )
    e = _peabiru.gtfs_errors(paths)
    return pd.DataFrame({
        "file": _strings(np.array(e["file"], dtype=object)),
        "line": _i32(e["line"]).copy(),
        "type": _strings(np.array(e["type"], dtype=object)),
        "field": _strings(np.array(e["field"], dtype=object)),
        "id": _strings(np.array(e["id"], dtype=object)),
        "priority": _strings(np.array(e["priority"], dtype=object)),
    })


__all__ = [
    "check_transit_availability",
    "find_snap",
    "get_gtfs_errors",
    "street_network_bbox",
    "street_network_to_sf",
    "transit_network_to_sf",
]
