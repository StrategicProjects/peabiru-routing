"""Public transport scenarios: modifications of the timetable, and the
network derived from another with them applied."""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Any, List, Optional, Sequence, Tuple, Union

import numpy as np
import pandas as pd

from . import _peabiru
from ._checks import INT_MAX, core_errors, is_integerish_value, is_number, whole
from ._network import Network, assert_network
from ._routing import _f64, _i32, _strings

_TIME = re.compile(r"^(\d{1,3}):([0-5]\d)(?::([0-5]\d))?$")

Ids = Union[str, Sequence[str]]


@dataclass(frozen=True)
class TransitModification:
    """One change to the public transport of a network, made by
    [`scale_frequency()`][peabiru.scale_frequency],
    [`remove_trips()`][peabiru.remove_trips],
    [`adjust_speed()`][peabiru.adjust_speed],
    [`add_stops()`][peabiru.add_stops], [`add_route()`][peabiru.add_route]
    or [`reroute()`][peabiru.reroute] and given to
    [`apply_transit_scenario()`][peabiru.apply_transit_scenario].

    Attributes
    ----------
    type : str
        ``"scale_frequency"``, ``"remove_trips"``, ``"adjust_speed"``,
        ``"add_stops"``, ``"add_route"`` or ``"reroute"``.
    route_id : tuple of str
        The routes (empty for ``add_stops``).
    direction_id : int or None
    pattern : tuple of int
        Empty for every pattern of the routes.
    trip_id : tuple of str
        Empty for every trip.
    start, end : int or None
        The time of day, in seconds after midnight of the service day.
    factor : float or None
    from_stop_id, to_stop_id : str or None
    stops : tuple
        The new stops of ``add_stops``, as ``(stop_id, lat, lon,
        stop_name)``; the stop ids of ``add_route``; the stops in between
        of ``reroute``.
    headways : tuple
        The periods of ``add_route``, as ``(start, end, headway)`` in
        seconds.
    speed : float or None
        In km/h.
    times : tuple of int or None
        The seconds of each stretch between two stops.
    dwell : int
    mode, route_short_name, service_id : str or None
    """

    type: str
    route_id: Tuple[str, ...]
    direction_id: Optional[int] = None
    pattern: Tuple[int, ...] = ()
    trip_id: Tuple[str, ...] = ()
    start: Optional[int] = None
    end: Optional[int] = None
    factor: Optional[float] = None
    from_stop_id: Optional[str] = None
    to_stop_id: Optional[str] = None
    stops: tuple = ()
    headways: Tuple[Tuple[int, int, int], ...] = ()
    speed: Optional[float] = None
    times: Optional[Tuple[int, ...]] = None
    dwell: int = 0
    mode: Optional[str] = None
    route_short_name: Optional[str] = None
    service_id: Optional[str] = None

    def _core(self) -> dict:
        new = self.type == "add_stops"
        return {
            "type": self.type,
            "route_id": list(self.route_id),
            "direction_id": self.direction_id,
            "pattern": list(self.pattern),
            "trip_id": list(self.trip_id),
            "start": self.start,
            "end": self.end,
            "factor": self.factor,
            "from_stop_id": self.from_stop_id,
            "to_stop_id": self.to_stop_id,
            "stop_id": [s[0] for s in self.stops] if new else list(self.stops),
            "stop_lat": [s[1] for s in self.stops] if new else [],
            "stop_lon": [s[2] for s in self.stops] if new else [],
            "stop_name": [s[3] for s in self.stops] if new else [],
            "headway_start": [h[0] for h in self.headways],
            "headway_end": [h[1] for h in self.headways],
            "headway": [h[2] for h in self.headways],
            "speed": self.speed,
            "times": None if self.times is None else list(self.times),
            "dwell": self.dwell,
            "mode": self.mode,
            "route_short_name": self.route_short_name,
            "service_id": self.service_id,
        }


def _time(x: Any, name: str) -> Optional[int]:
    """A time of day ``"HH:MM"`` or ``"HH:MM:SS"`` (hours can pass 24) in
    seconds; None for None."""
    if x is None:
        return None
    m = _TIME.match(x) if isinstance(x, str) else None
    if m is None:
        raise ValueError(
            f"'{name}' must be a time of day: a \"HH:MM\" or \"HH:MM:SS\" string "
            "(hours can pass 24)."
        )
    return int(m.group(1)) * 3600 + int(m.group(2)) * 60 + int(m.group(3) or 0)


def _ids(x: Any, name: str, none_ok: bool = True) -> Tuple[str, ...]:
    """The ids of an argument, without repeats: a string or a sequence of
    strings, with at least one unless ``none_ok``."""
    if x is None and none_ok:
        return ()
    values = [x] if isinstance(x, str) else list(x) if _is_sequence(x) else None
    if not values or not all(isinstance(v, str) and v for v in values):
        raise ValueError(
            f"'{name}' must be a string or a sequence of strings, the ids"
            + (", or None." if none_ok else ".")
        )
    return tuple(dict.fromkeys(values))


def _is_sequence(x: Any) -> bool:
    return isinstance(x, (list, tuple, set, frozenset, np.ndarray, pd.Series, pd.Index))


def _is_whole(x: Any, lowest: int) -> bool:
    """A whole number of at least ``lowest`` that fits 32 bits, within the
    tolerance of the other whole-number arguments."""
    return is_number(x) and -INT_MAX <= x <= INT_MAX and is_integerish_value(x) and whole(x) >= lowest


def _factor(factor: Any) -> float:
    if not (is_number(factor) and np.isfinite(factor) and factor > 0):
        raise ValueError("'factor' must be a positive number.")
    return float(factor)


def _modification(
    type: str, route_id: Any, direction_id: Any, pattern: Any, trip_id: Any,
    start: Any, end: Any, factor: Optional[float] = None,
    from_stop_id: Optional[str] = None, to_stop_id: Optional[str] = None,
    **more: Any,
) -> TransitModification:
    routes = () if type == "add_stops" else _ids(route_id, "route_id", none_ok=False)
    if direction_id is not None:
        if not (is_number(direction_id) and direction_id in (0, 1)):
            raise ValueError("'direction_id' must be 0, 1 or None.")
        direction_id = int(direction_id)
    if pattern is None:
        patterns: Tuple[int, ...] = ()
    else:
        values = [pattern] if is_number(pattern) else list(pattern) if _is_sequence(pattern) else None
        if not values or not all(_is_whole(v, 0) for v in values):
            raise ValueError(
                "'pattern' must be a pattern number (from 0) or a sequence of them, or None."
            )
        patterns = tuple(dict.fromkeys(whole(v) for v in values))
    start_s = _time(start, "start")
    end_s = _time(end, "end")
    if start_s is not None and end_s is not None and start_s >= end_s:
        raise ValueError("'start' must be before 'end'.")
    return TransitModification(
        type, routes, direction_id, patterns, _ids(trip_id, "trip_id"), start_s, end_s,
        factor, from_stop_id, to_stop_id, **more,
    )


def scale_frequency(
    route_id: Ids,
    factor: float,
    direction_id: Optional[int] = None,
    pattern: Union[int, Sequence[int], None] = None,
    trip_id: Optional[Ids] = None,
    start: Optional[str] = None,
    end: Optional[str] = None,
) -> TransitModification:
    """More or fewer departures on routes, for a public transport scenario.

    Describes one change to the timetable of a network, to give to
    [`apply_transit_scenario()`][peabiru.apply_transit_scenario]. Nothing
    is looked up here: the routes, patterns, trips and stops are checked
    when the scenario is applied.

    Parameters
    ----------
    route_id : str or sequence of str
        The GTFS ``route_id`` of the routes (as in
        [`transit_patterns()`][peabiru.transit_patterns]). An id that two
        feeds share names the routes of both.
    factor : float
        A positive number, what the number of departures is multiplied by
        (2: twice the departures, half the headway).
    direction_id : int, optional
        0 or 1: only the trips with this GTFS ``direction_id``.
    pattern : int or sequence of int, optional
        Only the trips of these patterns (numbered from 0, as in
        ``transit_patterns()``), which must be patterns of the routes.
    trip_id : str or sequence of str, optional
        Only the trips with these GTFS ``trip_id``s, as in the feed.
    start, end : str, optional
        ``"HH:MM"`` or ``"HH:MM:SS"`` (hours can pass 24, for trips after
        midnight of the service day): the time of day the modification is
        for, ``end`` not included. None for no limit on that side.

    Returns
    -------
    TransitModification

    Notes
    -----
    **Which trips.** A modification acts on the trips of the routes in
    ``route_id``. The other arguments narrow them down, one after the
    other: ``direction_id``, ``pattern``, ``trip_id`` and the time of day
    from ``start`` to ``end``. A scheduled trip is in the period when it
    leaves its first stop in it. Of a trip of ``frequencies.txt``, the part
    of its periods inside it is: an entry from 06:00 to 10:00 with
    ``start="07:00"`` and ``end="09:00"`` is changed from 07:00 to 09:00
    and stays as it was before and after. A selection that holds no trip
    is an error that says which modification, and at which step it became
    empty. The trips are those of every service of the feed: weekdays,
    Saturdays and Sundays alike.

    **Trips of frequencies.txt.** The headway of each period is divided by
    ``factor`` and rounded to the second (halves up, at least 1 second).

    **Scheduled trips** are taken group by group: the selected trips of
    one pattern and one service, in order of departure. A group of ``n``
    trips becomes one of ``m = round(n * factor)`` trips (halves up, at
    least 1; a group of a single trip is left as it is). The first and the
    last departure of the group stay, and the new departures in between
    are spread along the old ones: new trip ``j`` (from 0) stands at
    position ``j * (n - 1) / (m - 1)`` of the old sequence, and leaves at
    the time in that proportion between the two old departures around it
    (to the second, halves up). With ``m = 1`` the single trip stands in
    the middle. Where the old trips were evenly spaced so are the new
    ones, and where they were denser (a peak) the new ones are denser too.
    Each new trip runs with the times between stops of the old trip
    nearest to it in departure time (the earlier of two equally near). Of
    the new trips that follow the same old trip, the nearest to it keeps
    its ``trip_id`` and ``block_id``; the others are named
    ``"<trip_id>:s1"``, ``"<trip_id>:s2"``, ... and have no block.

    Trips come in whole numbers, group by group, so the departures of a
    route are multiplied by about ``factor``, not exactly: a group of four
    trips gains none with a factor of 1.1, and a short period leaves many
    routes with small groups.
    [`transit_scenario_summary()`][peabiru.transit_scenario_summary] gives
    the trips before and after, which say what was obtained.

    A ``factor`` of 1 changes nothing.

    Examples
    --------
    >>> import peabiru
    >>> peak = peabiru.scale_frequency(["CPTM L07", "CPTM L10"], 2, start="06:00", end="09:00")
    >>> peak.type, peak.route_id, peak.start, peak.end
    ('scale_frequency', ('CPTM L07', 'CPTM L10'), 21600, 32400)
    """
    return _modification(
        "scale_frequency", route_id, direction_id, pattern, trip_id, start, end,
        factor=_factor(factor),
    )


def remove_trips(
    route_id: Ids,
    direction_id: Optional[int] = None,
    pattern: Union[int, Sequence[int], None] = None,
    trip_id: Optional[Ids] = None,
    start: Optional[str] = None,
    end: Optional[str] = None,
) -> TransitModification:
    """Trips taken out of routes, for a public transport scenario.

    The selected scheduled trips are taken out. Of a trip of
    ``frequencies.txt``, the selected part of its periods is taken out, and
    the trip when no period is left. A pattern left without trips stays in
    the tables of [`transit_patterns()`][peabiru.transit_patterns] (with
    ``n_trips`` 0 and, having no trips to take it from, no
    ``direction_id``), so that the pattern numbers of the scenario are
    those of the network it came from.

    Parameters
    ----------
    route_id, direction_id, pattern, trip_id, start, end
        Which trips: see [`scale_frequency()`][peabiru.scale_frequency].

    Returns
    -------
    TransitModification

    Examples
    --------
    >>> import peabiru
    >>> late = peabiru.remove_trips("CPTM L07", direction_id=1, start="22:00")
    >>> late.type, late.direction_id, late.start, late.end
    ('remove_trips', 1, 79200, None)
    """
    return _modification("remove_trips", route_id, direction_id, pattern, trip_id, start, end)


def adjust_speed(
    route_id: Ids,
    factor: float,
    from_stop_id: Optional[str] = None,
    to_stop_id: Optional[str] = None,
    direction_id: Optional[int] = None,
    pattern: Union[int, Sequence[int], None] = None,
    trip_id: Optional[Ids] = None,
    start: Optional[str] = None,
    end: Optional[str] = None,
) -> TransitModification:
    """Faster or slower running on routes, for a public transport scenario.

    The running time of the selected trips is divided by ``factor``: the
    time from the departure from the first stop of the stretch to the
    arrival at each stop after it, rounded to the second (halves up). The
    time a trip stands at each stop and its departure from the first stop
    are kept, so every stop after the start of the stretch is reached
    earlier (``factor`` above 1) or later. Without ``from_stop_id`` and
    ``to_stop_id`` the stretch is the whole trip. With them it goes from
    the first time the pattern calls at ``from_stop_id`` to the next time
    it calls at ``to_stop_id``, and the stops after the stretch are
    shifted by the time gained or lost in it; patterns that do not call at
    the two stops in that order are not selected.

    A trip of ``frequencies.txt`` whose periods are only in part inside
    ``start`` and ``end`` is split in two: the trip itself keeps the
    periods outside, with the old times, and a trip named
    ``"<trip_id>:a1"`` has the periods inside, with the new ones.

    Parameters
    ----------
    route_id : str or sequence of str
        The routes: see [`scale_frequency()`][peabiru.scale_frequency].
    factor : float
        A positive number, what the speed is multiplied by (1.2: 20%
        faster).
    from_stop_id, to_stop_id : str, optional
        The stops (as ``"<feed>:<stop_id>"``, the ``stop_id`` of
        [`transit_patterns()`][peabiru.transit_patterns]) where the
        stretch with the new speed starts and ends. Both or neither.
    direction_id, pattern, trip_id, start, end
        Which trips: see [`scale_frequency()`][peabiru.scale_frequency].

    Returns
    -------
    TransitModification

    Examples
    --------
    >>> import peabiru
    >>> faster = peabiru.adjust_speed("CPTM L07", 1.2)
    >>> faster.type, faster.factor
    ('adjust_speed', 1.2)
    """
    factor = _factor(factor)
    for name, value in (("from_stop_id", from_stop_id), ("to_stop_id", to_stop_id)):
        if value is not None and not (isinstance(value, str) and value):
            raise ValueError(f"'{name}' must be a string, a stop id, or None.")
    if (from_stop_id is None) != (to_stop_id is None):
        raise ValueError("'from_stop_id' and 'to_stop_id' must be given together.")
    return _modification(
        "adjust_speed", route_id, direction_id, pattern, trip_id, start, end,
        factor=factor, from_stop_id=from_stop_id, to_stop_id=to_stop_id,
    )


_MODES = ("BUS", "TRAM", "SUBWAY", "RAIL", "FERRY", "CABLE_CAR", "GONDOLA", "FUNICULAR")


def _stop_list(x: Any, name: str, min_len: int) -> Tuple[str, ...]:
    """The stop ids of a line, in order (repeats allowed)."""
    if x is None and min_len == 0:
        return ()
    values = [x] if isinstance(x, str) and min_len == 0 else list(x) if _is_sequence(x) else None
    if values is None or len(values) < min_len or not all(isinstance(v, str) and v for v in values):
        raise ValueError(
            f"'{name}' must be a sequence of strings, stop ids"
            + (f", at least {min_len} of them." if min_len else ", or None.")
        )
    return tuple(values)


def _stretches(speed: Any, times: Any, n_stops: int) -> Tuple[Optional[float], Optional[Tuple[int, ...]]]:
    """``speed`` or ``times``, one of the two."""
    if (speed is None) == (times is None):
        raise ValueError(
            "Give 'speed' or 'times', one of the two: 'speed' in km/h along the streets "
            "between the stops, or 'times', the seconds of each stretch between two stops."
        )
    if speed is not None:
        if not (is_number(speed) and np.isfinite(speed) and speed > 0):
            raise ValueError("'speed' must be a positive number, in km/h.")
        return float(speed), None
    values = list(times) if _is_sequence(times) else None
    if not values or not all(_is_whole(v, 1) for v in values):
        raise ValueError("'times' must be a sequence of whole numbers of seconds, above 0.")
    if len(values) != n_stops - 1:
        raise ValueError(
            "'times' must have one time for each stretch between two stops: "
            f"{n_stops - 1}, not {len(values)}."
        )
    return None, tuple(whole(v) for v in values)


def _dwell(dwell: Any) -> int:
    if not _is_whole(dwell, 0):
        raise ValueError("'dwell' must be a whole number of seconds, from 0.")
    return whole(dwell)


def _string(x: Any, name: str, none_ok: bool = True) -> Optional[str]:
    if x is None and none_ok:
        return None
    if not (isinstance(x, str) and x):
        raise ValueError(f"'{name}' must be a string" + (", or None." if none_ok else "."))
    return x


def _records(x: Any, name: str, columns: Sequence[str], optional: Sequence[str] = ()) -> List[dict]:
    """The rows of a table given as a DataFrame, a mapping of columns or
    a sequence of mappings, with ``columns`` and maybe ``optional``."""
    if isinstance(x, pd.DataFrame):
        rows = x.to_dict("records")
    elif isinstance(x, dict):
        try:
            rows = pd.DataFrame(x).to_dict("records")
        except ValueError:
            rows = None
    elif _is_sequence(x) and all(isinstance(r, dict) for r in x):
        rows = list(x)
    else:
        rows = None
    names = ", ".join(f"'{c}'" for c in columns)
    if not rows or not all(all(c in r for c in columns) for r in rows):
        raise ValueError(
            f"'{name}' must be a DataFrame (or a sequence of dicts) with the columns {names}"
            + (f" (and maybe {', '.join(repr(c) for c in optional)})" if optional else "")
            + ", one row at least."
        )
    return rows


def add_stops(stops: Any) -> TransitModification:
    """New stops, for a public transport scenario.

    The new stops are linked to the streets as the stops of a GTFS feed
    are when a network is built (to the nearest street that can be walked,
    within 1.6 km), after the stops the network has and in the order
    given, and the transfers and the walking times around them are found
    as in a build. A stop that cannot be linked is an error that names it.
    The stops have no service until a route calls at them: give
    ``add_stops()`` before the [`add_route()`][peabiru.add_route] or
    [`reroute()`][peabiru.reroute] that uses them, in the same list or in
    an earlier scenario.

    Parameters
    ----------
    stops : pandas.DataFrame or sequence of dict
        One row per new stop: ``stop_id`` (str), ``lat`` and ``lon``
        (WGS 84) and, if wanted, ``stop_name``. A ``stop_id`` is taken as
        written and must not be one the network has (those are
        ``"<feed>:<stop_id>"``, as in
        [`transit_patterns()`][peabiru.transit_patterns]).

    Returns
    -------
    TransitModification

    Notes
    -----
    The network of the scenario has its own copy of the streets, so
    applying it takes longer and more memory than the other
    modifications. New stops cannot be added to a network built with
    elevation (a ``.tif`` file).

    Examples
    --------
    >>> import peabiru
    >>> new = peabiru.add_stops([{"stop_id": "new:1", "lat": -23.55, "lon": -46.63}])
    >>> new.type, new.stops
    ('add_stops', (('new:1', -23.55, -46.63, None),))
    """
    out = []
    for r in _records(stops, "stops", ("stop_id", "lat", "lon"), ("stop_name",)):
        stop_id, lat, lon, name = r["stop_id"], r["lat"], r["lon"], r.get("stop_name")
        if not (isinstance(stop_id, str) and stop_id):
            raise ValueError("'stop_id' of 'stops' must be strings, the ids.")
        for value, what, limit in ((lat, "lat", 90), (lon, "lon", 180)):
            if not (is_number(value) and np.isfinite(value) and abs(value) <= limit):
                raise ValueError(f"'{what}' of 'stops' must be numbers from -{limit} to {limit}.")
        if name is not None and not isinstance(name, str):
            if is_number(name) and np.isnan(name):
                name = None
            else:
                raise ValueError("'stop_name' of 'stops' must be strings or None.")
        out.append((stop_id, float(lat), float(lon), name))
    if len({s[0] for s in out}) != len(out):
        raise ValueError("'stop_id' of 'stops': each id must be given once.")
    return _modification("add_stops", None, None, None, None, None, None, stops=tuple(out))


def add_route(
    route_id: str,
    stops: Sequence[str],
    headways: Any,
    speed: Optional[float] = None,
    times: Optional[Sequence[int]] = None,
    route_short_name: Optional[str] = None,
    mode: str = "BUS",
    direction_id: Optional[int] = None,
    dwell: int = 0,
    service_id: Optional[str] = None,
) -> TransitModification:
    """A new route, for a public transport scenario.

    Adds one pattern of a new route: a trip that leaves the first stop
    every ``headway`` seconds in each period of ``headways``, as an entry
    of ``frequencies.txt`` with ``exact_times = 0`` (the routing functions
    take the departures as unknown within the headway). For the way back,
    give a second ``add_route()`` with the same ``route_id``, the stops in
    the other order and the other ``direction_id`` (both with
    ``direction_id``, the same ``mode`` and ``route_short_name``).

    Parameters
    ----------
    route_id : str
        The id of the new route, which must not be a route of the network.
    stops : sequence of str
        The stops the route calls at, in order (as ``"<feed>:<stop_id>"``,
        the ``stop_id`` of [`transit_patterns()`][peabiru.transit_patterns],
        or the id of a stop added by [`add_stops()`][peabiru.add_stops]),
        at least two.
    headways : pandas.DataFrame or sequence of dict
        One row per period of the day: ``start`` and ``end`` (``"HH:MM"``
        or ``"HH:MM:SS"``; hours can pass 24; ``end`` not included) and
        ``headway`` (seconds, above 0). The periods must not overlap.
    speed : float, optional
        In km/h. Give ``speed`` or ``times``.
    times : sequence of int, optional
        The seconds of each stretch between two stops in a row (above 0),
        one fewer than the stops.
    route_short_name : str, optional
    mode : str
        ``"BUS"`` (the default), ``"TRAM"``, ``"SUBWAY"``, ``"RAIL"``,
        ``"FERRY"``, ``"CABLE_CAR"``, ``"GONDOLA"`` or ``"FUNICULAR"``.
    direction_id : int, optional
        0 or 1, the GTFS ``direction_id`` of the new trip.
    dwell : int
        Seconds the trip stands at each stop but the first and the last.
    service_id : str, optional
        The GTFS ``service_id`` of a service of the network (as in the
        ``trips`` table of ``transit_patterns()``). None for every day.

    Returns
    -------
    TransitModification

    Notes
    -----
    **Days.** By default the trip runs every day from the first to the
    last date on which the network has service, on a service named
    ``"peabiru:every_day"`` that the scenario adds;
    [`check_transit_availability()`][peabiru.check_transit_availability]
    then shows service on every one of those days.

    **Times.** The time of each stretch between two stops is given in
    ``times``, or comes from ``speed``: the length of the shortest way
    between the two stops along the streets that cars may use (one-way
    streets respected, turn restrictions not), at ``speed`` km/h, rounded
    to the second and at least 1 second. Two stops without such a way
    between them are an error that names them.

    **Line.** The route is drawn along the same ways on the streets (with
    ``times``, where there is no way between two stops, along a straight
    line), so that [`transit_network_to_sf()`][peabiru.transit_network_to_sf], the
    geometries of [`detailed_itineraries()`][peabiru.detailed_itineraries]
    and the distances of ``transit_patterns()``,
    [`transit_supply()`][peabiru.transit_supply] and
    [`assign_demand()`][peabiru.assign_demand] work as for a route of a
    feed. Passengers can board and leave at every stop. The route has the
    agency of the routes that call at its stops when they share one.

    Examples
    --------
    >>> import peabiru
    >>> line = peabiru.add_route(
    ...     "new_line", ["spo:1", "spo:2", "spo:3"],
    ...     headways=[{"start": "06:00", "end": "09:00", "headway": 600},
    ...               {"start": "09:00", "end": "20:00", "headway": 1200}],
    ...     speed=20, route_short_name="N1")
    >>> line.type, line.route_id, line.headways
    ('add_route', ('new_line',), ((21600, 32400, 600), (32400, 72000, 1200)))
    """
    route_id = _string(route_id, "route_id", none_ok=False)
    stop_ids = _stop_list(stops, "stops", 2)
    periods = []
    for r in _records(headways, "headways", ("start", "end", "headway")):
        start = _time(r["start"], "start' of 'headways")
        end = _time(r["end"], "end' of 'headways")
        headway = r["headway"]
        if start is None or end is None or start >= end:
            raise ValueError("Each 'start' of 'headways' must be before its 'end'.")
        if not _is_whole(headway, 1):
            raise ValueError("'headway' of 'headways' must be whole numbers of seconds, above 0.")
        periods.append((start, end, whole(headway)))
    speed, times = _stretches(speed, times, len(stop_ids))
    if mode not in _MODES:
        raise ValueError("'mode' must be one of " + ", ".join(f'"{m}"' for m in _MODES) + ".")
    return _modification(
        "add_route", route_id, direction_id, None, None, None, None,
        stops=stop_ids, headways=tuple(periods), speed=speed, times=times,
        dwell=_dwell(dwell), mode=mode,
        route_short_name=_string(route_short_name, "route_short_name"),
        service_id=_string(service_id, "service_id"),
    )


def reroute(
    route_id: Ids,
    from_stop_id: str,
    to_stop_id: str,
    via: Optional[Sequence[str]] = None,
    speed: Optional[float] = None,
    times: Optional[Sequence[int]] = None,
    dwell: int = 0,
    direction_id: Optional[int] = None,
    pattern: Union[int, Sequence[int], None] = None,
    trip_id: Optional[Ids] = None,
    start: Optional[str] = None,
    end: Optional[str] = None,
) -> TransitModification:
    """Trips of routes sent another way between two of their stops, for a
    public transport scenario.

    From the first call of a trip at ``from_stop_id`` to its next call at
    ``to_stop_id``, the stops in between are replaced by those of ``via``
    (none, by default: the trips go from one to the other without
    stopping). The times up to the departure from ``from_stop_id`` are
    kept; the new stretches take ``times`` or the time ``speed`` gives (as
    in [`add_route()`][peabiru.add_route]), with ``dwell`` seconds at each
    stop of ``via``; and the times from ``to_stop_id`` on are shifted by
    what was gained or lost, with the time the trip stood there kept.

    Parameters
    ----------
    route_id : str or sequence of str
        The routes: see [`scale_frequency()`][peabiru.scale_frequency].
    from_stop_id, to_stop_id : str
        The stops where the new way starts and ends (as
        ``"<feed>:<stop_id>"``). Patterns that do not call at the two in
        that order are not selected.
    via : sequence of str, optional
        The stops the trips call at between the two, in order: stops of
        the network or added by [`add_stops()`][peabiru.add_stops].
    speed : float, optional
        In km/h. Give ``speed`` or ``times``.
    times : sequence of int, optional
        The seconds of each new stretch between two stops in a row (above
        0), one more than the stops of ``via``.
    dwell : int
        Seconds the trips stand at each stop of ``via``.
    direction_id, pattern, trip_id, start, end
        Which trips: see [`scale_frequency()`][peabiru.scale_frequency].

    Returns
    -------
    TransitModification

    Notes
    -----
    The chosen trips move to a new pattern of the route, added after the
    patterns the network has (or to the pattern of the route that has
    those stops already). The old pattern stays, with the trips that were
    not chosen: those of other times of day keep the old way. A trip of
    ``frequencies.txt`` whose periods are only in part inside ``start``
    and ``end`` is split in two: the trip itself keeps the periods outside
    on the old way, and a trip named ``"<trip_id>:r1"`` has the periods
    inside on the new one. The new pattern is drawn along the old line up
    to ``from_stop_id`` and after ``to_stop_id``, and along the streets in
    between.

    Examples
    --------
    >>> import peabiru
    >>> way = peabiru.reroute("CPTM L07", "spo:1", "spo:4", via=["new:1"], times=[90, 120],
    ...                       dwell=15, start="12:00", end="18:00")
    >>> way.type, way.stops, way.times, way.start
    ('reroute', ('new:1',), (90, 120), 43200)
    """
    from_stop_id = _string(from_stop_id, "from_stop_id", none_ok=False)
    to_stop_id = _string(to_stop_id, "to_stop_id", none_ok=False)
    stop_ids = _stop_list(via, "via", 0)
    speed, times = _stretches(speed, times, len(stop_ids) + 2)
    return _modification(
        "reroute", route_id, direction_id, pattern, trip_id, start, end,
        from_stop_id=from_stop_id, to_stop_id=to_stop_id,
        stops=stop_ids, speed=speed, times=times, dwell=_dwell(dwell),
    )


def apply_transit_scenario(
    network: Network,
    modifications: Union[TransitModification, Sequence[TransitModification]],
) -> Network:
    """Apply a public transport scenario to a network.

    Gives a new network: ``network`` changed by the modifications, one
    after the other. The new network is used like any other, by every
    function of the package, and ``network`` stays as it was, so results
    before and after are two calls with two networks.
    [`transit_scenario_summary()`][peabiru.transit_scenario_summary] says
    what each modification did.

    Parameters
    ----------
    network : Network
    modifications : TransitModification or sequence of TransitModification
        Made by [`scale_frequency()`][peabiru.scale_frequency],
        [`remove_trips()`][peabiru.remove_trips],
        [`adjust_speed()`][peabiru.adjust_speed],
        [`add_stops()`][peabiru.add_stops],
        [`add_route()`][peabiru.add_route] and
        [`reroute()`][peabiru.reroute], applied in order: each one sees
        the network the ones before it left.

    Returns
    -------
    Network
        With an empty sequence, ``network`` itself.

    Notes
    -----
    What the two networks hold in common in memory depends on the
    scenario. With changes to the timetable alone (``scale_frequency()``,
    ``remove_trips()``, ``adjust_speed()``) it is the streets, the stops
    and the walking times between them, and only the timetables of the
    patterns that change are copied: a scenario takes a fraction of a
    second and little memory, whatever the size of the network. With new
    routes or trips sent another way (``add_route()``, ``reroute()``) the
    transfers between stops are found again for the new network. With new
    stops (``add_stops()``) the new network has its own copy of the
    streets, with the new stops linked to them, and of the walking times
    from the stops. A scenario can be applied to a scenario, saved with
    [`save_network()`][peabiru.save_network] and pickled.

    Patterns keep their numbers, stops and lines, and new stops and
    patterns come after the ones the network has, so the tables of
    [`transit_patterns()`][peabiru.transit_patterns] and
    [`transit_supply()`][peabiru.transit_supply] of the two networks can be
    compared row by row. The results are those of a network built from
    GTFS feeds with the same changes written into them, except for what a
    build takes from the order of the trips (the pattern numbers, the
    order of the routes, and the line of a pattern, drawn along the shape
    of its first trip).

    The modifications change public transport only: ``fare_structure`` and
    the street scenarios (``new_carspeeds``, ``new_lts``) of the routing
    functions work on the new network as on any other.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> scenario = peabiru.apply_transit_scenario(network, [
    ...     peabiru.scale_frequency("CPTM L07", 2, start="06:00", end="10:00"),
    ...     peabiru.adjust_speed("CPTM L10", 1.2),
    ...     peabiru.remove_trips("CPTM L11", direction_id=1),
    ... ])
    >>> summary = peabiru.transit_scenario_summary(scenario)
    >>> summary[["type", "route_id", "patterns", "departures_before", "departures_after"]]
                  type  route_id  patterns  departures_before  departures_after
    0  scale_frequency  CPTM L07         2                 76               150
    1     adjust_speed  CPTM L10         2                364               364
    2     remove_trips  CPTM L11         1                223                 0
    >>> before = peabiru.transit_supply(network, "2019-05-13")
    >>> after = peabiru.transit_supply(scenario, "2019-05-13")
    >>> int(before.trips.sum()), int(after.trips.sum())
    (7948, 7799)
    """
    assert_network(network)
    if isinstance(modifications, TransitModification):
        modifications = [modifications]
    ok = _is_sequence(modifications) and all(
        isinstance(m, TransitModification) for m in modifications
    )
    if not ok:
        raise ValueError(
            "'modifications' must be a modification or a sequence of modifications: "
            "make them with scale_frequency(), remove_trips(), adjust_speed(), add_stops(), "
            "add_route() and reroute()."
        )
    mods: List[TransitModification] = list(modifications)
    if not mods:
        return network
    with core_errors("apply_transit_scenario"):
        core = _peabiru.apply_transit_scenario(network._core, [m._core() for m in mods])
    return Network(core, network.data_path, network.elevation, network.has_tif)


def transit_scenario_summary(network: Network) -> pd.DataFrame:
    """What each modification of a public transport scenario did.

    Parameters
    ----------
    network : Network
        A network, usually one
        [`apply_transit_scenario()`][peabiru.apply_transit_scenario] gave.

    Returns
    -------
    pandas.DataFrame
        One row per modification, in the order they were applied (along
        every scenario that led to the network; no rows for a network as
        built):

        - ``modification``: its position, from 1;
        - ``type``: ``"scale_frequency"``, ``"remove_trips"``,
          ``"adjust_speed"``, ``"add_stops"``, ``"add_route"`` or
          ``"reroute"``;
        - ``route_id``: the routes, separated by ``|`` (empty for
          ``add_stops``);
        - ``factor``: NaN for the types that take none;
        - ``patterns``: patterns with selected trips; for ``add_route``,
          the pattern added (1);
        - ``stops_added``: stops added to the network (``add_stops``);
        - ``trips_before`` and ``trips_after``: scheduled trips selected,
          and the trips in their place afterwards (for ``reroute``, the
          same trips, on their new way);
        - ``departures_before`` and ``departures_after``: departures of the
          selected parts of the periods of trips of ``frequencies.txt``
          (one at the start of each period and every headway after it,
          before its end), and of the periods in their place afterwards
          (for ``add_route``, none before and the departures of the new
          route after).

        The counts are over every service of the feeds, not those of one
        date: for a date, compare
        [`transit_supply()`][peabiru.transit_supply] of the two networks.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> len(peabiru.transit_scenario_summary(network))
    0
    >>> faster = peabiru.apply_transit_scenario(network, peabiru.adjust_speed("CPTM L07", 1.2))
    >>> peabiru.transit_scenario_summary(faster)[["modification", "type", "factor"]]
       modification          type  factor
    0             1  adjust_speed     1.2
    """
    assert_network(network)
    r = _peabiru.transit_scenario_summary(network._core)
    return pd.DataFrame({
        "modification": _i32(r["modification"]).copy(),
        "type": _strings(np.array(r["type"], dtype=object)),
        "route_id": _strings(np.array(r["route_id"], dtype=object)),
        "factor": _f64(r["factor"]).copy(),
        "patterns": _i32(r["patterns"]).copy(),
        "stops_added": _i32(r["stops_added"]).copy(),
        "trips_before": _i32(r["trips_before"]).copy(),
        "trips_after": _i32(r["trips_after"]).copy(),
        "departures_before": np.array(r["departures_before"], dtype=np.int64),
        "departures_after": np.array(r["departures_after"], dtype=np.int64),
    })
