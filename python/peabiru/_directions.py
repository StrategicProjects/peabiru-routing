"""driving_directions(): the maneuvers of the car trip of each pair."""

from __future__ import annotations

import math
from typing import Any, Dict, Optional, Tuple, Union

import numpy as np
import pandas as pd

from . import _peabiru
from ._assign import (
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
    direction. When no trip gets to the one-way street of a destination
    within the time limits, the destination meets the nearest street with two
    ways instead. [`detailed_itineraries()`][peabiru.detailed_itineraries] and
    the travel time matrices leave the one-way streets out: their points meet
    the nearest street with two ways. Where both points of a pair meet the
    same streets by either rule, the way is that of
    [`detailed_itineraries()`][peabiru.detailed_itineraries] with
    ``mode="CAR"`` and the same arguments, and the durations of the pair add
    up to the duration of that itinerary; near one-way streets the two trips
    can start and end on other streets and take other times.

    The distances and the lines are of what is driven, from the place where
    the origin meets the street to the one where the destination does: an
    itinerary has the whole of its first and last street segments in its
    distance and line, and the metres between the points and the streets in
    its distance. The seconds of those two stretches, on foot at
    ``walk_speed``, are in the durations of the first maneuver and of the last
    one before ``arrive``; their metres are not counted.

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
    max_car_time, max_trip_duration, new_carspeeds, carspeed_scale, n_threads, verbose, progress
        As in [`travel_time_matrix()`][peabiru.travel_time_matrix].
    walk_speed : float, default 3.6
        Walking speed in km/h between the points and the streets.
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
        - ``distance``, ``duration``: the metres driven and the seconds
          from this maneuver to the next, 0 for the last;
        - ``bearing_before``, ``bearing_after``: the bearings the junction
          is reached and left by, degrees from north (0 to 359); missing
          before the first maneuver and after the last;
        - ``lon``, ``lat``: where it happens;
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
        When the network was built without street names.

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
            bool(drop_geometry), scenario, osrm,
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
