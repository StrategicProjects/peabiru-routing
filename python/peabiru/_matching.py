"""match_trace() and read_trace(): lines and GPS traces matched to the
streets."""

from __future__ import annotations

import csv
import json
import math
import os
import sys
import warnings
from dataclasses import dataclass
from typing import Any, Iterable, List, Optional, Sequence, Tuple, Union

import numpy as np
import pandas as pd

from . import _checkmate as cm
from . import _peabiru
from ._assign import _is_geodataframe, assign_n_threads, check_messages
from ._checks import (
    assert_flag,
    assert_number,
    assert_string,
    core_errors,
    fail_assert,
    scalar,
    unsupported,
)
from ._directions import _maneuver_columns, _one_of, _osrm_arg, _with_lines
from ._network import Network, PathLike, assert_network
from ._routing import _f64, _i32, _strings
from ._scenario import scenario_spec

Number = Union[int, float]

_OUTPUTS = ("route", "points", "directions")
_FILES = (".gpx", ".kml", ".kmz", ".geojson", ".json", ".csv")
#: the names of a feature, the first it has is the id of its traces
_ID_COLUMNS = ("trace_id", "id", "name")


def match_trace(
    network: Network,
    trace: Any,
    mode: str = "CAR",
    radius: Number = 50,
    gps_accuracy: Number = 10,
    output: str = "route",
    format: str = "table",
    geometry: Optional[str] = None,
    driving_side: Optional[str] = None,
    drop_geometry: bool = False,
    new_carspeeds: Optional[Any] = None,
    carspeed_scale: float = 1,
    n_threads: Optional[Number] = math.inf,
    verbose: bool = False,
    progress: bool = True,
) -> Any:
    """Match lines and GPS traces to the streets.

    Map matching: the streets that lines, or the points of GPS traces,
    follow by car. The result is the route along the streets with every
    street edge driven, the place of each point on them, or the directions a
    driver would have been given.

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network];
        for ``output="directions"``, with ``street_names=True``.
    trace : str, os.PathLike, pandas.DataFrame, geopandas.GeoDataFrame, geopandas.GeoSeries or shapely lines
        The traces, one or more:

        - the path of a ``.gpx``, ``.kml``, ``.geojson``, ``.json`` or
          ``.csv`` file, as [`read_trace()`][peabiru.read_trace] reads it;
        - a DataFrame of points with columns ``lon`` and ``lat`` (WGS 84)
          and, for more than one trace, ``trace_id``. The order of the rows
          is the order the points were passed by, and traces come in the
          order they first appear. Without ``trace_id`` all are one trace,
          ``"1"``;
        - a GeoDataFrame or GeoSeries of ``LineString`` or
          ``MultiLineString`` in EPSG:4326, or shapely lines (one or a list,
          longitude first), each line a trace. The id of a row is the first
          it has of the columns ``trace_id``, ``id`` and ``name``, when no
          other row has it, and else its number, from 1; the second line of
          the same row has ``/2`` after it.
    mode : str, default "CAR"
        What went along the traces: only ``"CAR"`` is supported.
    radius : float, default 50
        Metres between a point and the streets it may be on, at most. More
        than 0, up to 1000.
    gps_accuracy : float, default 10
        How far the points are from where the car was, metres (their
        standard deviation). More than 0, up to 1000.
    output : {"route", "points", "directions"}, default "route"
        What to return: one row per stretch, per point or per maneuver.
    format : {"table", "osrm"}, default "table"
        ``"table"`` or, with ``output="directions"`` only, ``"osrm"``: one
        JSON text per trace, in the format of OSRM's match answer (see the
        notes below).
    geometry : {"polyline6", "polyline", "geojson"}, optional
        For ``format="osrm"`` only: how the lines are written, encoded with
        6 decimal places (``"polyline6"``, used when it is not given) or 5
        (``"polyline"``), or as GeoJSON.
    driving_side : {"right", "left"}, optional
        For ``format="osrm"`` only: the side of the road the steps report,
        ``"right"`` when it is not given. It changes no maneuver.
    drop_geometry : bool, default False
        Whether to return a ``pandas.DataFrame`` without the lines. It must
        be False with ``format="osrm"``, which needs them;
        ``output="points"`` has no lines either way.
    new_carspeeds, carspeed_scale, n_threads, verbose, progress
        As in [`travel_time_matrix()`][peabiru.travel_time_matrix].

    Returns
    -------
    geopandas.GeoDataFrame or pandas.DataFrame
        The first column is ``trace_id``, text. With ``output="route"``, one
        row per stretch, in order:

        - ``stretch``: its number in the trace, from 1;
        - ``matched``: whether it is along the streets, False for a gap;
        - ``first_point``, ``last_point``: the points of the trace at its
          ends, by their numbers, from 1. A gap runs from the last point of
          the stretch before it to the first of the one after it;
        - ``distance``: metres, driven or, for a gap, of its line;
        - ``duration``: seconds of the drive; missing for a gap;
        - ``edge_ids``: the street edges driven, in order, a string such as
          ``"[12, 14, 20]"`` that [`street_edges()`][peabiru.street_edges]
          takes; ``"[]"`` for a gap. An edge driven twice is there twice;
        - ``geometry``, unless ``drop_geometry``: the line driven or, for a
          gap, that of the trace (shapely ``LineString`` in EPSG:4326).

        With ``output="points"``, a DataFrame with one row per point:

        - ``point``: its number in the trace, from 1, and ``lon``, ``lat``,
          as given;
        - ``matched``: whether it is on a stretch along the streets. The
          columns after ``stretch`` are missing when it is not;
        - ``stretch``: the stretch it is on;
        - ``edge_id``, ``osm_id``: the street edge and the OpenStreetMap way
          it is part of;
        - ``offset``: metres along the edge from its start;
        - ``distance``: metres between the point and its place on the
          street;
        - ``matched_lon``, ``matched_lat``: that place.

        With ``output="directions"``, one row per maneuver of each stretch
        along the streets: ``stretch`` and the columns of
        [`driving_directions()`][peabiru.driving_directions] from ``step``
        on. With ``format="osrm"``, one row per trace: ``trace_id`` and
        ``osrm``, the JSON text (``json.loads()`` reads it).

        The whole numbers that may be missing are nullable: ``duration`` and
        ``edge_id`` are ``Int32`` and ``osm_id`` is ``Int64``.

    Warns
    -----
    UserWarning
        When a trace follows no street that a car may use.

    Raises
    ------
    UnsupportedError
        For any ``mode`` but the car.
    ValueError
        When a trace or a file cannot be read as one, or, for the
        directions, when the network was built without street names.

    Notes
    -----
    Of all the ways to drive by the points of a trace, the most likely is
    taken, by the hidden Markov model of Newson and Krumm [1]_: a point may
    be on any street open to cars within ``radius`` metres, the nearer the
    likelier, and from one point to the next the car takes the fastest way,
    with the turn costs and the turn restrictions of the network, the
    likelier the closer its length is to the straight line between the two.
    Points may be a few metres or some kilometres apart, but between points
    far apart the fastest way is all there is to go by.

    **radius and gps_accuracy.** The default ``gps_accuracy``, 10, is for the
    points of a phone. For a line drawn along the streets, such as that of
    an itinerary, 5 or less also gives back loops and side streets of a few
    tens of metres, which 10 may take for errors of the points. Points
    closer to each other than twice this say nothing of where the car goes
    and are placed on the way found by the others. Keep ``radius`` at four
    times ``gps_accuracy`` or more: with less, points that are on a street
    are left out and the trace breaks into pieces. For noisy points raise
    both, as in ``gps_accuracy=20, radius=100``; a larger radius takes
    longer.

    **Gaps.** A trace comes in stretches: along the streets, or gaps, where
    it keeps the line it came with. There is a gap at the points with no
    street near enough, between two points with no way from one to the
    other, or only one much longer than the straight line (more than five
    times it and 100 m), and where the points cross a street without
    following it. A gap is never an error.

    **What is not done.** Times and heights of the points are not read:
    durations are those of the network, as in a car itinerary along the same
    way. A KMZ file has to be unzipped first. A car that turns round and
    goes back by less than five times ``gps_accuracy`` is taken for an error
    of the points. Which of two streets drawn one on the other was driven
    cannot be told.

    **The format of OSRM.** With ``format="osrm"`` each trace has the JSON of
    a match answer of [OSRM](https://project-osrm.org), for the programs
    that read those. ``matchings`` has a route per stretch along the
    streets, with one leg whose steps are the maneuvers, as
    [`driving_directions()`][peabiru.driving_directions] writes them.
    ``tracepoints`` has one element per point, ``null`` for those of a gap:
    the ``name`` and ``location`` of its place on the street, the
    ``distance`` to it, ``matchings_index``, from 0, and ``waypoint_index``,
    0 for the first point of the stretch, 1 for the last and ``null`` for
    those between. A trace on no street has
    ``{"code":"NoMatch","message":"Could not match the trace."}``. There is
    no ``confidence``, ``alternatives_count`` nor ``hint``.

    References
    ----------
    .. [1] Newson, P. and Krumm, J. (2009). Hidden Markov map matching
       through noise and sparseness. *Proceedings of the 17th ACM SIGSPATIAL
       International Conference on Advances in Geographic Information
       Systems*, 336-343. <https://doi.org/10.1145/1653771.1653818>

    Examples
    --------
    >>> import pandas as pd
    >>> import peabiru
    >>> network = peabiru.build_network(
    ...     peabiru.sample_data_path(), n_threads=2, street_names=True)
    >>> ride = pd.DataFrame({  # some points of a drive, a few metres off
    ...     "lon": [-46.6295, -46.6290, -46.6291, -46.6309, -46.6330],
    ...     "lat": [-23.5560, -23.5547, -23.5559, -23.5563, -23.5564],
    ... })
    >>> route = peabiru.match_trace(network, ride, drop_geometry=True, n_threads=2)
    >>> print(route[["matched", "first_point", "last_point"]].to_string(index=False))
     matched  first_point  last_point
        True            1           5
    >>> edges = peabiru.street_edges(network, route["edge_ids"].iloc[0])
    >>> edges["name"].dropna().unique()[:2].tolist()
    ['Rua Doutor Lund', 'Viela dos Estudantes']
    """
    assert_network(network)
    assert_string(mode, "mode")
    if str(scalar(mode)).upper() != "CAR":
        unsupported(
            f'mode "{scalar(mode)}" in match_trace()',
            ': traces are matched to the streets of cars ("CAR")',
        )
    _assert_metres(radius, "radius")
    _assert_metres(gps_accuracy, "gps_accuracy")
    output = _one_of(output, "output", _OUTPUTS)
    assert_flag(drop_geometry, "drop_geometry")
    drop = bool(scalar(drop_geometry))
    osrm = _osrm_arg(format, geometry, driving_side, drop)
    if osrm is not None and output != "directions":
        raise ValueError(
            'format="osrm" gives the directions: it goes with output="directions", '
            f'not "{output}".'
        )
    threads = assign_n_threads(n_threads)
    check_messages(verbose, progress)
    if output == "directions" and not network._core.info()["street_names"]:
        raise ValueError(
            'match_trace() with output="directions" needs the names of the streets, and '
            "the network was built without them. Build it with "
            "build_network(street_names=True)."
        )
    lines = osrm is None and output != "points" and not drop
    if lines:
        try:
            import geopandas  # noqa: F401
            import shapely  # noqa: F401
        except ImportError as e:  # pragma: no cover - depends on the environment
            raise ImportError(
                "match_trace() with geometry needs geopandas (and shapely): "
                "pip install 'peabiru[geo]', or use drop_geometry=True"
            ) from e
    scenario = scenario_spec(new_carspeeds, carspeed_scale, None, network)
    t = _assign_trace(trace)

    with core_errors("match_trace"):
        r = _peabiru.match_trace(
            network._core, t.ids, t.n_points, t.lat.tobytes(), t.lon.tobytes(),
            float(scalar(radius)), float(scalar(gps_accuracy)), output, threads,
            drop, scenario, osrm,
        )
    if r["lost"]:
        warnings.warn(
            f"{len(r['lost'])} trace(s) follow no street that a car may use: "
            + ", ".join(f'"{i}"' for i in r["lost"]) + ".",
            stacklevel=2,
        )
    ids = np.array(t.ids, dtype=object)
    if osrm is not None:
        return pd.DataFrame({
            "trace_id": _strings(ids),
            "osrm": _strings(np.array(r["osrm"], dtype=object)),
        })
    columns = {"trace_id": _strings(ids[_i32(r["trace"])])}
    if output == "route":
        columns.update({
            "stretch": _i32(r["stretch"]).copy(),
            "matched": np.array(r["matched"], dtype=bool),
            "first_point": _i32(r["first_point"]).copy(),
            "last_point": _i32(r["last_point"]).copy(),
            "distance": _i32(r["distance"]).copy(),
            "duration": pd.array(r["duration"], dtype="Int32"),
            "edge_ids": _strings(np.array(r["edge_ids"], dtype=object)),
        })
    elif output == "points":
        columns.update({
            "point": _i32(r["point"]).copy(),
            "lon": _f64(r["lon"]).copy(),
            "lat": _f64(r["lat"]).copy(),
            "matched": np.array(r["matched"], dtype=bool),
            "stretch": _i32(r["stretch"]).copy(),
            "edge_id": pd.array(r["edge_id"], dtype="Int32"),
            "osm_id": pd.array(r["osm_id"], dtype="Int64"),
            **{c: _f64(r[c]).copy()
               for c in ("offset", "distance", "matched_lon", "matched_lat")},
        })
    else:
        columns.update({"stretch": _i32(r["stretch"]).copy(), **_maneuver_columns(r)})
    df = pd.DataFrame(columns)
    return _with_lines(df, r) if lines else df


def read_trace(path: PathLike) -> pd.DataFrame:
    """Read the points of GPS traces from a file.

    The points of the tracks, routes or lines of a file as a table, to look
    at, to filter or to change before
    [`match_trace()`][peabiru.match_trace], which takes it (and the path of
    the file as well).

    Parameters
    ----------
    path : str or os.PathLike
        A file whose traces are:

        - ``.gpx``: each segment of each track and each route. Waypoints
          alone are not, and what is inside ``extensions`` is not read;
        - ``.kml``: each line, those of a ``MultiGeometry`` one each, and
          each ``gx:Track``. A ``.kmz`` is a zipped ``.kml`` and has to be
          unzipped first;
        - ``.geojson``, ``.json``: each line. Other geometries are left out,
          with a warning;
        - ``.csv``: the rows with columns ``lon`` and ``lat``, by
          ``trace_id`` when there is such a column.

    Returns
    -------
    pandas.DataFrame
        One row per point, in the order of the file: ``trace_id`` (text),
        ``point`` (its number in the trace, from 1), ``lon`` and ``lat``
        (degrees).

        The id of a trace is the name of its track, route or placemark, or
        the first that a GeoJSON feature has of ``trace_id`` and ``id`` in
        its properties, its own ``id``, and ``name``, when no other of the
        file has it, and else its number in the file, from 1; the second
        trace of the same one has ``/2`` after it. Times and heights are not
        read.

    Raises
    ------
    FileNotFoundError
        When there is no such file.
    ValueError
        When the file has no traces or cannot be read.

    Examples
    --------
    >>> import pathlib, tempfile
    >>> import peabiru
    >>> path = pathlib.Path(tempfile.mkdtemp()) / "ride.gpx"
    >>> _ = path.write_text('''<gpx><trk><name>ride</name><trkseg>
    ...   <trkpt lat="-23.5560" lon="-46.6296"/>
    ...   <trkpt lat="-23.5559" lon="-46.6330"/>
    ... </trkseg></trk></gpx>''')
    >>> peabiru.read_trace(path)
      trace_id  point      lon      lat
    0     ride      1 -46.6296 -23.5560
    1     ride      2 -46.6330 -23.5559
    """
    t = _from_file(path, "path")
    n = np.array(t.n_points, dtype=np.int64)
    return pd.DataFrame({
        "trace_id": _strings(np.repeat(np.array(t.ids, dtype=object), n)),
        "point": np.concatenate([np.arange(1, k + 1, dtype=np.int32) for k in n]),
        "lon": t.lon,
        "lat": t.lat,
    })


def _assert_metres(x: Any, name: str) -> None:
    assert_number(x, name, lower=0, upper=1000)
    if scalar(x) == 0:
        fail_assert(name, "Element 1 is not > 0")


@dataclass
class _Traces:
    """The points of all the traces, one after the other, ``n_points`` of
    each."""

    ids: List[str]
    n_points: List[int]
    lon: np.ndarray
    lat: np.ndarray


def _assign_trace(trace: Any) -> _Traces:
    if isinstance(trace, (str, os.PathLike)):
        return _from_file(trace, "trace")
    if _is_geodataframe(trace):
        _check_crs(trace)
        names = [trace[c].tolist() for c in _ID_COLUMNS
                 if c in trace.columns and c != trace.geometry.name]
        return _from_shapes(trace.geometry, [_first_id(v) for v in zip(*names)] or None)
    if isinstance(trace, pd.DataFrame):
        for c in ("lon", "lat"):
            if c in trace.columns:
                col = trace[c]
                if not pd.api.types.is_numeric_dtype(col) or pd.api.types.is_bool_dtype(col):
                    fail_assert(f"trace${c}", "Must be of type 'numeric'", TypeError)
        return _from_table(trace, "trace")
    gpd = sys.modules.get("geopandas")
    if gpd is not None and isinstance(trace, gpd.GeoSeries):
        _check_crs(trace)
        return _from_shapes(trace)
    shapely = sys.modules.get("shapely")
    if shapely is not None:
        if isinstance(trace, shapely.Geometry):
            return _from_shapes([trace])
        if isinstance(trace, (list, tuple, np.ndarray)) and len(trace) > 0:
            if all(isinstance(g, shapely.Geometry) for g in trace):
                return _from_shapes(trace)
    raise TypeError(
        "'trace' must be the path of a file, a 'DataFrame' of points with 'lon' and "
        "'lat', or lines (a 'GeoDataFrame', a 'GeoSeries' or shapely lines)."
    )


def _check_crs(x: Any) -> None:
    if x.crs is None or x.crs.to_epsg() != 4326:
        raise ValueError(
            "'trace' CRS must be WGS 84 (EPSG 4326). Please use either set_crs() to "
            "set it or to_crs() to reproject it."
        )


def _from_file(path: Any, name: str) -> _Traces:
    if not isinstance(path, (str, os.PathLike)):
        fail_assert(name, "Must be a path (str or os.PathLike)", TypeError)
    file = os.path.expanduser(os.fspath(path))
    extension = os.path.splitext(str(file))[1].lower()
    if extension not in _FILES:
        raise ValueError(
            f"'{name}' must be a .gpx, .kml, .geojson, .json or .csv file, not \"{path}\"."
        )
    if not os.path.isfile(file):
        raise FileNotFoundError(f"File '{path}' does not exist")
    if extension == ".csv":
        return _from_csv(file)
    if extension in (".geojson", ".json"):
        return _from_geojson(file)
    # the engine reads these, and says what a KMZ is
    r = _peabiru.read_traces(file)
    return _Traces(r["ids"], _i32(r["n_points"]).tolist(), _f64(r["lon"]).copy(),
                   _f64(r["lat"]).copy())


def _from_csv(file: str) -> _Traces:
    with open(file, encoding="utf-8-sig", newline="") as f:
        rows = [r for r in csv.reader(f) if r]
    names = [c.strip() for c in rows[0]] if rows else []
    columns: dict = {}
    for c in ("trace_id", "lon", "lat"):
        if c not in names:
            continue
        k = names.index(c)
        columns[c] = [r[k] if k < len(r) else "" for r in rows[1:]]
        if c == "trace_id":
            continue
        for i, v in enumerate(columns[c]):
            v = v.strip()
            try:
                columns[c][i] = math.nan if v in ("", "NA") else float(v)
            except ValueError:
                raise ValueError(f'{file}: {c} "{v}" of row {i + 1} is not a number.') from None
    return _from_table(pd.DataFrame(columns), file)


def _from_table(x: pd.DataFrame, name: str) -> _Traces:
    """The points of a table, by ``trace_id`` in the order these first
    appear."""
    cm.cm_assert(cm.check_names([str(c) for c in x.columns], must_include=["lon", "lat"]), name)
    if len(x) == 0:
        raise ValueError(f"'{name}' has no points.")
    lon = x["lon"].to_numpy(dtype=np.float64, na_value=np.nan)
    lat = x["lat"].to_numpy(dtype=np.float64, na_value=np.nan)
    missing = np.flatnonzero(np.isnan(lon) | np.isnan(lat))
    if len(missing) > 0:
        raise ValueError(
            f"A coordinate is missing in row {missing[0] + 1} of '{name}': leave the point out."
        )
    if "trace_id" not in x.columns:
        return _Traces(["1"], [len(lon)], lon, lat)
    ids = [_id_text(v) for v in x["trace_id"].tolist()]
    if None in ids:
        raise ValueError(f"The trace_id is missing in row {ids.index(None) + 1} of '{name}'.")
    number: dict = {}
    at = np.array([number.setdefault(i, len(number)) for i in ids])
    rows = np.argsort(at, kind="stable")
    return _Traces(list(number), np.bincount(at).tolist(), lon[rows], lat[rows])


def _from_shapes(shapes: Iterable[Any], names: Optional[List[Optional[str]]] = None) -> _Traces:
    """The lines of shapely geometries, each a trace."""
    import shapely

    def lines(g: Any) -> Tuple[List[np.ndarray], int]:
        if g is None:
            return [], 1
        if g.geom_type == "LineString":
            return [shapely.get_coordinates(g)], 0
        if g.geom_type in ("MultiLineString", "GeometryCollection") and len(g.geoms) > 0:
            parts = [lines(p) for p in g.geoms]
            return [line for p in parts for line in p[0]], sum(p[1] for p in parts)
        return [], int(g.geom_type != "MultiLineString")

    return _from_lines([lines(g) for g in shapes], names, "'trace'")


def _from_geojson(file: str) -> _Traces:
    try:
        with open(file, encoding="utf-8-sig") as f:
            v = json.load(f)
    except ValueError as e:
        raise ValueError(f"{file}: not GeoJSON: {e}") from None

    def position(p: Any) -> Tuple[float, float]:
        lon, lat = p[0], p[1]
        if any(isinstance(x, bool) or not isinstance(x, (int, float)) for x in (lon, lat)):
            raise TypeError
        return float(lon), float(lat)

    def line(coordinates: Any) -> np.ndarray:
        if not isinstance(coordinates, list):
            raise TypeError
        return np.array([position(p) for p in coordinates], dtype=np.float64).reshape(-1, 2)

    def lines(g: Any) -> Tuple[List[np.ndarray], int]:
        kind = g.get("type") if isinstance(g, dict) else g
        if kind == "LineString":
            return [line(g["coordinates"])], 0
        if kind == "MultiLineString":
            return [line(c) for c in g["coordinates"]], 0
        if kind == "GeometryCollection":
            parts = [lines(p) for p in g.get("geometries") or []]
            return [line for p in parts for line in p[0]], sum(p[1] for p in parts)
        if kind is None or kind in ("Point", "MultiPoint", "Polygon", "MultiPolygon"):
            return [], 1
        raise ValueError(f"{file}: not GeoJSON: a geometry of no known type")

    features = v.get("features") if isinstance(v, dict) else None
    parts, names = [], []
    for f in features if isinstance(features, list) else [v]:
        feature = f if isinstance(f, dict) else {}
        try:
            parts.append(lines(feature.get("geometry") if feature.get("type") == "Feature" else f))
        except (TypeError, KeyError, IndexError):
            raise ValueError(f"{file}: bad coordinates in a geometry") from None
        p = feature.get("properties")
        p = p if isinstance(p, dict) else {}
        own = (p.get("trace_id"), p.get("id"), feature.get("id"), p.get("name"))
        names.append(_first_id(v for v in own if not isinstance(v, bool)))
    return _from_lines(parts, names, file)


def _from_lines(
    parts: Sequence[Tuple[List[np.ndarray], int]], names: Optional[List[Optional[str]]], name: str
) -> _Traces:
    """The traces of features, each with its lines and how many of its
    geometries are something else, which are left out."""
    kept = [(None if names is None else names[k], lines)
            for k, (lines, _) in enumerate(parts) if lines]
    # a line with no points is no trace
    kept = [(n, [line for line in lines if len(line) > 0]) for n, lines in kept]
    xy = [line for _, lines in kept for line in lines]
    others = sum(n for _, n in parts)
    if not xy:
        raise ValueError(
            f"{name} has no lines (LineString, MultiLineString)"
            + (": give points as a 'DataFrame' with 'lon' and 'lat'" if others else "") + "."
        )
    if others:
        # at the call of match_trace() or read_trace()
        warnings.warn(f"{others} geometry(ies) of {name} other than lines are left out.",
                      stacklevel=_depth())
    ids = _peabiru.trace_ids([(n, len(lines)) for n, lines in kept])
    points = np.concatenate(xy)
    return _Traces(ids, [len(line) for line in xy], points[:, 0].copy(), points[:, 1].copy())


def _depth() -> int:
    """The ``stacklevel``, seen from the caller of this, of the first frame
    out of this module."""
    level, frame = 1, sys._getframe(1)
    while frame is not None and frame.f_globals.get("__name__") == __name__:
        level, frame = level + 1, frame.f_back  # type: ignore[assignment]
    return level


def _first_id(values: Iterable[Any]) -> Optional[str]:
    return next((i for i in map(_id_text, values) if i is not None), None)


def _id_text(x: Any) -> Optional[str]:
    """An id as text, None for a missing or a blank one; whole numbers
    without decimals."""
    if isinstance(x, str):
        return x if x.strip() else None
    if x is None or isinstance(x, (list, dict)) or pd.isna(x):
        return None
    if isinstance(x, (float, np.floating)):
        x = float(x)
        return f"{x:.0f}" if x.is_integer() and abs(x) < 1e15 else repr(x)
    return str(x)
