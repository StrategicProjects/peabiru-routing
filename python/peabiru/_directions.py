"""driving_directions(): the maneuvers of the car trip of each pair."""

from __future__ import annotations

import math
from typing import Any, Dict, Optional, Sequence, Tuple, Union

import numpy as np
import pandas as pd

from . import _peabiru
from ._assign import (
    assign_avoid,
    assign_departure,
    assign_max_street_time,
    assign_max_trip_duration,
    assign_mode,
    assign_n_threads,
    assign_points_input,
    check_messages,
    check_speed,
)
from ._checks import assert_flag, assert_string, core_errors, scalar
from ._itinerary import _expand_od_pairs
from ._network import Network, assert_network
from ._routing import _f64, _i32, _strings
from ._scenario import scenario_spec

Number = Union[int, float]

_FORMATS = ("table", "osrm")
_GEOMETRIES = ("polyline6", "polyline", "geojson")
_SIDES = ("right", "left")


def _one_of(x: Any, name: str, choices: Tuple[str, ...]) -> str:
    assert_string(x, name)
    x = scalar(x)
    if x not in choices:
        listed = ", ".join(f'"{c}"' for c in choices[:-1])
        raise ValueError(f"'{name}' must be {listed} or \"{choices[-1]}\", not \"{x}\".")
    return str(x)


def _osrm_arg(
    format: Any, geometry: Any, driving_side: Any, drop_geometry: bool
) -> Optional[Tuple[str, str]]:
    """The arguments of the two formats: ``None`` for the table,
    ``(geometry, driving_side)`` for the text of OSRM."""
    fmt = _one_of(format, "format", _FORMATS)
    g = None if geometry is None else _one_of(geometry, "geometry", _GEOMETRIES)
    s = None if driving_side is None else _one_of(driving_side, "driving_side", _SIDES)
    if fmt == "table":
        for name, value in (("geometry", g), ("driving_side", s)):
            if value is not None:
                raise ValueError(
                    f"'{name}' is an argument of format=\"osrm\": leave it out with "
                    'format="table".'
                )
        return None
    if drop_geometry:
        raise ValueError("format=\"osrm\" needs the lines: 'drop_geometry' must be False.")
    return g or "polyline6", s or "right"


def _maneuver_columns(r: Dict[str, Any]) -> Dict[str, Any]:
    """The columns of maneuvers from ``step`` on."""

    def text(name: str) -> pd.Series:
        return _strings(np.array(r[name], dtype=object))

    return {
        "step": _i32(r["step"]).copy(),
        "type": text("type"),
        "modifier": text("modifier"),
        "exit": pd.array(r["exit"], dtype="Int32"),
        "name": text("name"),
        "ref": text("ref"),
        "destination": text("destination"),
        "destination_ref": text("destination_ref"),
        "junction_ref": text("junction_ref"),
        "distance": _i32(r["distance"]).copy(),
        "duration": _i32(r["duration"]).copy(),
        "bearing_before": pd.array(r["bearing_before"], dtype="Int32"),
        "bearing_after": pd.array(r["bearing_after"], dtype="Int32"),
        "lon": _f64(r["lon"]).copy(),
        "lat": _f64(r["lat"]).copy(),
        # on a network with road features
        **({
            "toll_distance": _i32(r["toll_distance"]).copy(),
            "ferry_distance": _i32(r["ferry_distance"]).copy(),
            "unpaved_distance": _i32(r["unpaved_distance"]).copy(),
            "not_avoided": text("not_avoided"),
        } if "not_avoided" in r else {}),
    }


def _with_lines(df: pd.DataFrame, r: Dict[str, Any]) -> Any:
    """``df`` with the line of each row, from ``n_points``, ``x`` and ``y``."""
    import geopandas as gpd
    import shapely

    ends = np.cumsum(_i32(r["n_points"]))
    xy = np.column_stack([_f64(r["x"]), _f64(r["y"])])
    lines = [shapely.LineString(xy[s:e]) for s, e in zip(np.concatenate([[0], ends]), ends)]
    return gpd.GeoDataFrame(df, geometry=gpd.GeoSeries(lines, crs="EPSG:4326"))


def driving_directions(
    network: Network,
    origins: pd.DataFrame,
    destinations: pd.DataFrame,
    departure_datetime: Optional[Any] = None,
    max_car_time: Number = math.inf,
    max_trip_duration: Number = 120,
    walk_speed: float = 3.6,
    all_to_all: bool = False,
    new_carspeeds: Optional[Any] = None,
    carspeed_scale: float = 1,
    n_threads: Optional[Number] = math.inf,
    verbose: bool = False,
    progress: bool = True,
    drop_geometry: bool = False,
    format: str = "table",
    geometry: Optional[str] = None,
    driving_side: Optional[str] = None,
    avoid: Optional[Union[str, Sequence[str]]] = None,
) -> Any:
    """Driving directions between origin-destination pairs.

    What a driver is told along the fastest car trip of each pair: one row
    per maneuver (depart, turn, take a ramp, leave a roundabout by its
    second exit, arrive), with the street that follows, the metres and
    seconds to the next maneuver, and the line between the two. It needs a
    network built with ``build_network(street_names=True)``; any other is
    an error.

    The way is the fastest one. Each point meets the nearest street that a car
    may use, one-way streets included but not motorways, tunnels and covered
    ways, and the car leaves a one-way street, or arrives by it, in its
    direction. An origin whose nearest place on a street is a junction is at
    the junction: the car leaves by any of the streets there, whichever serves
    the trip best. When no trip gets to the one-way street of a destination
    within the time limits, the destination meets the nearest street with two
    ways instead. [`detailed_itineraries()`][peabiru.detailed_itineraries] and
    the travel time matrices leave the one-way streets out: their points meet
    the nearest street with two ways. Where both points of a pair meet the same
    streets by either rule, and the origin is not at a junction, the way is
    that of [`detailed_itineraries()`][peabiru.detailed_itineraries] with
    ``mode="CAR"`` and the same arguments; near one-way streets the two trips
    can start and end on other streets and take other times, and from a
    junction the itinerary, which leaves it along the street that the point
    meets, can take longer.

    The distances, the durations and the lines are of what is driven: the
    metres and the seconds along the streets, from the place where the origin
    meets its street to the one where the destination meets its own. The way
    between each point and its street is in none of them, so that from a point
    to itself there are 0 m and 0 s.
    [`detailed_itineraries()`][peabiru.detailed_itineraries] and
    [`travel_time_matrix()`][peabiru.travel_time_matrix] do count it, on foot
    at their ``walk_speed``, so their times are longer for points away from a
    street. An itinerary also has its metres in the distance, and the whole of
    its first and last street segments in its distance and line.

    The limits ``max_trip_duration`` and ``max_car_time`` are of the time
    driven too: a pair has rows when their durations add up to the limit or
    less. In [`detailed_itineraries()`][peabiru.detailed_itineraries] and the
    travel time matrices the same arguments are of the time from point to
    point, the way to the streets included, so a pair may have directions and
    no itinerary within the same limit.

    Parameters
    ----------
    network : Network
        A network built with
        [`build_network(street_names=True)`][peabiru.build_network].
    origins, destinations : pandas.DataFrame
        Points with columns ``id``, ``lon`` and ``lat`` (WGS 84), or
        ``geopandas.GeoDataFrame`` of points in EPSG:4326 with an ``id``
        column. Paired row by row, unless ``all_to_all``; a single point is
        repeated to match the other.
    departure_datetime : datetime.datetime, optional
        The current time by default. The times of a car do not depend on
        it: it is checked and changes nothing else.
    max_car_time : int or float, default math.inf
        The maximum time in minutes by car, which here is the whole trip,
        from street to street.
    max_trip_duration : int, default 120
        The maximum trip duration in minutes: of the time driven, the sum of
        the ``duration`` of a pair.
    new_carspeeds, carspeed_scale, n_threads, verbose, progress
        As in [`travel_time_matrix()`][peabiru.travel_time_matrix].
    walk_speed : float, default 3.6
        Walking speed in km/h between the points and the streets. That way
        counts for no ``distance``, no ``duration`` and no limit: the speed
        changes neither the pairs that have a trip nor the seconds of one. (Of
        ways that take the same seconds, a network with ``car_hierarchy`` may
        give another.)
    all_to_all : bool, default False
        Whether to route from every origin to every destination.
    drop_geometry : bool, default False
        Whether to return a ``pandas.DataFrame`` without the lines. It must
        be False with ``format="osrm"``, which needs them.
    format : {"table", "osrm"}, default "table"
        ``"table"``: one row per maneuver. ``"osrm"``: one JSON text per
        pair, in the format of OSRM's route answer (see the notes below).
    geometry : {"polyline6", "polyline", "geojson"}, optional
        For ``format="osrm"`` only: how the lines are written, encoded with
        6 decimal places (``"polyline6"``, used when it is not given) or 5
        (``"polyline"``), or as GeoJSON.
    driving_side : {"right", "left"}, optional
        For ``format="osrm"`` only: the side of the road the steps report,
        ``"right"`` when it is not given. It changes no maneuver.
    avoid : str or sequence of str, optional
        What the trips keep off: any of ``"toll"``, ``"ferry"`` and
        ``"unpaved"``; nothing by default. It needs a network built with
        ``build_network(road_features=True)``; any other is an error (see the
        Notes).

    Returns
    -------
    geopandas.GeoDataFrame or pandas.DataFrame
        With ``format="table"``, one row per maneuver, in the order they
        are driven (pairs without a car trip have no rows), and the columns:

        - ``from_id``, ``to_id``: the pair;
        - ``step``: the number of the maneuver in its pair, from 1;
        - ``type``: ``"depart"``, ``"turn"``, ``"continue"`` (a turn that
          stays on the same street), ``"new name"``, ``"merge"``,
          ``"on ramp"``, ``"off ramp"``, ``"fork"``, ``"end of road"``,
          ``"roundabout"``, ``"exit roundabout"`` or ``"arrive"``;
        - ``modifier``: which way: ``"straight"``, ``"slight right"``,
          ``"right"``, ``"sharp right"``, ``"uturn"``, ``"sharp left"``,
          ``"left"`` or ``"slight left"``; ``None`` at the two ends;
        - ``exit``: of a ``"roundabout"``, the number of the exit taken,
          not counting the service ways passed (``highway=service``:
          driveways, car parks); missing for any other maneuver, and for a
          trip that ends on the ring;
        - ``name``, ``ref``, ``destination``, ``destination_ref``,
          ``junction_ref``: the name of the street after the maneuver (for
          a roundabout, of the street taken out of it), its number, where
          it leads, the numbers of the roads it leads to and the number of
          the exit, as in [`street_edges()`][peabiru.street_edges];
          ``None`` where it has none;
        - ``distance``, ``duration``: the metres and the seconds driven
          from this maneuver to the next, 0 for the last;
        - ``bearing_before``, ``bearing_after``: the bearings the junction
          is reached and left by, degrees from north (0 to 359); missing
          before the first maneuver and after the last;
        - ``lon``, ``lat``: where it happens;
        - ``toll_distance``, ``ferry_distance``, ``unpaved_distance``, only on
          a network built with ``road_features=True``: the metres of
          ``distance`` that have a toll, are on a ferry and are unpaved;
        - ``not_avoided``, on such a network too: what ``avoid`` asked for and
          could not be avoided, its names with ``;`` between them, as in
          ``"toll;ferry"``, and ``""`` when nothing was given up. It is the same
          in every row of a pair;
        - ``geometry``, unless ``drop_geometry``: the line driven from this
          maneuver to the next (shapely ``LineString`` in EPSG:4326; for
          the last, its place twice).

        Text columns are of object dtype, ``exit`` and the bearings
        nullable ``Int32``, the other integers ``int32``. With
        ``format="osrm"``, a DataFrame with one row per pair, those without
        a trip included, and the columns ``from_id``, ``to_id`` and
        ``osrm``, the JSON text (``json.loads()`` reads it).

    Raises
    ------
    ValueError
        When the network was built without street names, or without road
        features and ``avoid`` is given.

    Notes
    -----
    A junction gets a maneuver when there is something to say: not at a
    bend where no other street meets, nor where the way goes on as anyone
    would expect, as along a road that a ramp leaves. Where other streets
    meet and a car may take none of them, only a turn of more than 40
    degrees is told. The ramps are those of motorways and trunk roads
    (``motorway_link``, ``trunk_link``); the links of lesser roads are
    streets like others. Junctions a few metres apart that a driver takes
    for one (a slip lane, the two carriageways of a divided road, two side
    streets not quite in front of each other) get one maneuver or none. A
    street that changes name with no turn is told when the new one is
    followed for 200 m or more, and not when the road keeps its number.
    Nothing is told at a junction less than 1 m from where the drive starts
    or ends.

    No text is given: ``type`` and ``modifier`` are words of a fixed list,
    those of the route steps of [OSRM](https://project-osrm.org), to write
    the instructions from, in any language.

    **Avoiding tolls, ferries and unpaved streets.** On a network built with
    ``build_network(road_features=True)``, ``avoid`` keeps the trips off any
    of ``"toll"``, ``"ferry"`` and ``"unpaved"``. It is a ban, however much
    longer the way is, with three exceptions:

    - the streets that the two points are on may have any of them (an origin
      at a junction starts along one to avoid only when no other way leads
      from there to the rest of the streets);
    - a point may have nothing else around it, as a farm on an unpaved road
      has: the car then takes the fastest way out to the rest of the streets,
      and the ban holds from there on. The same goes, backwards, for a
      destination. Those ways take no ferry that is to be avoided;
    - when there is still no trip within the time limits, as few of them as
      possible are given up, tolls before ferries and ferries before unpaved
      streets. ``not_avoided`` says which.

    A destination on a one-way street meets the nearest street with two ways
    instead only when no trip gets to its own within the time limits,
    whatever is given up: a trip to its street that has to break the ban is
    given first.

    The columns ``toll_distance``, ``ferry_distance`` and
    ``unpaved_distance`` have the metres driven on each, those of the
    exceptions too.

    **The format of OSRM.** With ``format="osrm"`` each pair has the JSON of
    a route answer of OSRM whose steps are the maneuvers, for the programs
    that read those: ``code``, two ``waypoints`` and one route with one leg.
    Its metres and seconds are those of the table and ``weight`` is the
    seconds; ``summary`` has the two streets with the most metres; ``exit``
    is on both steps of a roundabout; ``intersections`` has the junction of
    the maneuver alone. A pair without a trip has
    ``{"code":"NoRoute","message":"No route found between points"}``,
    whatever the reason: no way for a car, a point far from any street, or a
    trip over the time limit. There is no ``distance`` nor ``hint`` in the
    waypoints, and no voice or banner instructions, annotations or lanes.
    On a network built with ``road_features=True``, the intersection of a step
    along a toll, a ferry or an unpaved street has ``classes``, with those of
    ``"toll"``, ``"ferry"`` and ``"unpaved"`` that the step has.
    The steps are not always those OSRM would give for the same way: see
    [Driving directions](driving-directions.md#differences-from-osrms-steps).

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(
    ...     peabiru.sample_data_path(), n_threads=2, street_names=True)
    >>> points = peabiru.sample_points()
    >>> steps = peabiru.driving_directions(
    ...     network, points.iloc[[0]], points.iloc[[20]],
    ...     drop_geometry=True, n_threads=2,
    ... )
    >>> steps["type"].iloc[0], steps["type"].iloc[-1]
    ('depart', 'arrive')
    >>> answer = peabiru.driving_directions(
    ...     network, points.iloc[[0]], points.iloc[[20]], format="osrm", n_threads=2)
    >>> answer["osrm"].iloc[0][:28]
    '{"code":"Ok","waypoints":[{"'
    """
    assert_network(network)
    assert_flag(all_to_all, "all_to_all")
    o = assign_points_input(origins, "origins", unique_ids=bool(all_to_all))
    d = assign_points_input(destinations, "destinations", unique_ids=bool(all_to_all))
    o, d = _expand_od_pairs(o, d, all_to_all)
    mode_list = assign_mode("CAR", "WALK")
    departure = assign_departure(departure_datetime, mode_list)
    car = assign_max_street_time(max_car_time, None, max_trip_duration, "car")
    trip = assign_max_trip_duration(max_trip_duration, mode_list, car, car, car)
    check_speed(walk_speed, "walk")
    assert_flag(drop_geometry, "drop_geometry")
    osrm = _osrm_arg(format, geometry, driving_side, bool(drop_geometry))
    threads = assign_n_threads(n_threads)
    check_messages(verbose, progress)
    if not network._core.info()["street_names"]:
        raise ValueError(
            "driving_directions() needs the names of the streets, and the network was "
            "built without them. Build it with build_network(street_names=True)."
        )
    avoided = assign_avoid(avoid, network)
    scenario = scenario_spec(new_carspeeds, carspeed_scale, None, network)
    if osrm is None and not drop_geometry:
        try:
            import geopandas  # noqa: F401
            import shapely  # noqa: F401
        except ImportError as e:  # pragma: no cover - depends on the environment
            raise ImportError(
                "driving_directions() with geometry needs geopandas (and shapely): "
                "pip install 'peabiru[geo]', or use drop_geometry=True"
            ) from e

    with core_errors("driving_directions"):
        r = _peabiru.driving_directions(
            network._core, o.lat_bytes(), o.lon_bytes(), d.lat_bytes(), d.lon_bytes(),
            departure.seconds, car, trip, float(walk_speed), threads,
            bool(drop_geometry), scenario, osrm, avoided,
        )
    if osrm is not None:
        return pd.DataFrame({
            "from_id": _strings(o.ids),
            "to_id": _strings(d.ids),
            "osrm": _strings(np.array(r["osrm"], dtype=object)),
        })

    pair = _i32(r["pair"])
    df = pd.DataFrame({
        "from_id": _strings(o.ids[pair]),
        "to_id": _strings(d.ids[pair]),
        **_maneuver_columns(r),
    })
    return df if drop_geometry else _with_lines(df, r)
