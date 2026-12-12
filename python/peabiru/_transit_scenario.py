"""Public transport scenarios: modifications of the timetable, and the
network derived from another with them applied."""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Any, List, Optional, Sequence, Tuple, Union

import numpy as np
import pandas as pd

from . import _peabiru
from ._checks import core_errors, is_number
from ._network import Network, assert_network
from ._routing import _f64, _i32, _strings

_TIME = re.compile(r"^(\d{1,3}):([0-5]\d)(?::([0-5]\d))?$")

Ids = Union[str, Sequence[str]]


@dataclass(frozen=True)
class TransitModification:
    """One change to the timetable of a network, made by
    [`scale_frequency()`][peabiru.scale_frequency],
    [`remove_trips()`][peabiru.remove_trips] or
    [`adjust_speed()`][peabiru.adjust_speed] and given to
    [`apply_transit_scenario()`][peabiru.apply_transit_scenario].

    Attributes
    ----------
    type : str
        ``"scale_frequency"``, ``"remove_trips"`` or ``"adjust_speed"``.
    route_id : tuple of str
        The routes.
    direction_id : int or None
    pattern : tuple of int
        Empty for every pattern of the routes.
    trip_id : tuple of str
        Empty for every trip.
    start, end : int or None
        The time of day, in seconds after midnight of the service day.
    factor : float or None
    from_stop_id, to_stop_id : str or None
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

    def _core(self) -> tuple:
        return (
            self.type, list(self.route_id), self.direction_id, list(self.pattern),
            list(self.trip_id), self.start, self.end, self.factor, self.from_stop_id,
            self.to_stop_id,
        )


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


def _factor(factor: Any) -> float:
    if not (is_number(factor) and np.isfinite(factor) and factor > 0):
        raise ValueError("'factor' must be a positive number.")
    return float(factor)


def _modification(
    type: str, route_id: Any, direction_id: Any, pattern: Any, trip_id: Any,
    start: Any, end: Any, factor: Optional[float] = None,
    from_stop_id: Optional[str] = None, to_stop_id: Optional[str] = None,
) -> TransitModification:
    routes = _ids(route_id, "route_id", none_ok=False)
    if direction_id is not None:
        if not (is_number(direction_id) and direction_id in (0, 1)):
            raise ValueError("'direction_id' must be 0, 1 or None.")
        direction_id = int(direction_id)
    if pattern is None:
        patterns: Tuple[int, ...] = ()
    else:
        values = [pattern] if is_number(pattern) else list(pattern) if _is_sequence(pattern) else None
        if not values or not all(is_number(v) and v == int(v) and v >= 0 for v in values):
            raise ValueError(
                "'pattern' must be a pattern number (from 0) or a sequence of them, or None."
            )
        patterns = tuple(dict.fromkeys(int(v) for v in values))
    start_s = _time(start, "start")
    end_s = _time(end, "end")
    if start_s is not None and end_s is not None and start_s >= end_s:
        raise ValueError("'start' must be before 'end'.")
    return TransitModification(
        type, routes, direction_id, patterns, _ids(trip_id, "trip_id"), start_s, end_s,
        factor, from_stop_id, to_stop_id,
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


def apply_transit_scenario(
    network: Network,
    modifications: Union[TransitModification, Sequence[TransitModification]],
) -> Network:
    """Apply a public transport scenario to a network.

    Gives a new network: ``network`` with the timetable changed by the
    modifications, one after the other. The new network is used like any
    other, by every function of the package, and ``network`` stays as it
    was, so results before and after are two calls with two networks.
    [`transit_scenario_summary()`][peabiru.transit_scenario_summary] says
    what each modification did.

    Parameters
    ----------
    network : Network
    modifications : TransitModification or sequence of TransitModification
        Made by [`scale_frequency()`][peabiru.scale_frequency],
        [`remove_trips()`][peabiru.remove_trips] and
        [`adjust_speed()`][peabiru.adjust_speed], applied in order: each
        one sees the timetable the ones before it left.

    Returns
    -------
    Network
        With an empty sequence, ``network`` itself.

    Notes
    -----
    The streets, the stops and the walking times between them are the same
    in memory for the two networks, and only the timetables of the
    patterns that change are copied: a scenario takes a fraction of a
    second and little memory, whatever the size of the network. A scenario
    can be applied to a scenario, saved with
    [`save_network()`][peabiru.save_network] and pickled.

    Patterns keep their numbers, stops and lines, so the tables of
    [`transit_patterns()`][peabiru.transit_patterns] and
    [`transit_supply()`][peabiru.transit_supply] of the two networks can be
    compared row by row. The results are those of a network built from
    GTFS feeds with the same changes written into them, except for what a
    build takes from the first trip of each pattern (the pattern numbers,
    and the line of a pattern, drawn along the shape of its first trip).

    The modifications change the timetable only: ``fare_structure`` and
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
            "make them with scale_frequency(), remove_trips() and adjust_speed()."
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
        - ``type``: ``"scale_frequency"``, ``"remove_trips"`` or
          ``"adjust_speed"``;
        - ``route_id``: the routes, separated by ``|``;
        - ``factor``: NaN for ``remove_trips``;
        - ``patterns``: patterns with selected trips;
        - ``trips_before`` and ``trips_after``: scheduled trips selected,
          and the trips in their place afterwards;
        - ``departures_before`` and ``departures_after``: departures of the
          selected parts of the periods of trips of ``frequencies.txt``
          (one at the start of each period and every headway after it,
          before its end), and of the periods in their place afterwards.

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
        "trips_before": _i32(r["trips_before"]).copy(),
        "trips_after": _i32(r["trips_after"]).copy(),
        "departures_before": np.array(r["departures_before"], dtype=np.int64),
        "departures_after": np.array(r["departures_after"], dtype=np.int64),
    })
