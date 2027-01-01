"""What the timetable of a network offers on a date, and the vehicles that
run it: transit_supply() and transit_vehicles()."""

from __future__ import annotations

import datetime as _dt
import re
import warnings
from typing import Any, Dict, List, Optional, Sequence, Tuple, Union

import numpy as np
import pandas as pd

from . import _peabiru
from ._checks import SupplyDirectionWarning, assert_count, assert_number, core_errors
from ._network import Network, assert_network
from ._routing import _f64, _i32, _strings

DateLike = Union[str, _dt.date]
TimeBands = Union[Sequence[Tuple[str, str]], pd.DataFrame]

_ISO = re.compile(r"^\d{4}-\d{2}-\d{2}$")
_TIME = re.compile(r"^(\d{1,3}):([0-5]\d)(?::([0-5]\d))?$")


def _date(date: Any) -> int:
    """A single date, a ``"YYYY-MM-DD"`` string or a date (a datetime
    counts as its date), as the number yyyymmdd."""
    if isinstance(date, _dt.datetime):
        date = date.date()
    if isinstance(date, _dt.date):
        return date.year * 10000 + date.month * 100 + date.day
    if not isinstance(date, str):
        raise TypeError("'date' must be a single \"YYYY-MM-DD\" string or a date.")
    if not _ISO.match(date):
        raise ValueError(
            "Invalid date format found in 'date'. Please use the strict \"'YYYY-MM-DD'\" format."
        )
    try:
        d = _dt.date.fromisoformat(date)
    except ValueError:
        raise ValueError(
            "Could not parse 'date'. The date is logically invalid (e.g., '2025-02-29')."
        ) from None
    return d.year * 10000 + d.month * 100 + d.day


def _time(x: Any, what: str) -> int:
    m = _TIME.match(x) if isinstance(x, str) else None
    if m is None:
        shown = f'"{x}"' if isinstance(x, str) else type(x).__name__
        raise ValueError(
            f"'time_bands': the {what} of every band must be a time of day. "
            f'Use "HH:MM" or "HH:MM:SS" (hours can pass 24), not {shown}.'
        )
    return int(m.group(1)) * 3600 + int(m.group(2)) * 60 + int(m.group(3) or 0)


def _bands(time_bands: Any) -> List[Tuple[int, int]]:
    """The bands as seconds (empty for the single band of the whole day)."""
    if time_bands is None:
        return []
    shape = (
        "'time_bands' must be a DataFrame with the columns 'start' and 'end', "
        "or a sequence of (start, end) pairs of strings."
    )
    if isinstance(time_bands, pd.DataFrame):
        if not {"start", "end"} <= set(time_bands.columns):
            raise ValueError(shape)
        pairs = list(zip(time_bands["start"].tolist(), time_bands["end"].tolist()))
    elif isinstance(time_bands, (list, tuple)):
        pairs = []
        for b in time_bands:
            if not (isinstance(b, (list, tuple)) and len(b) == 2):
                raise ValueError(shape)
            pairs.append((b[0], b[1]))
    else:
        raise TypeError(shape)
    if not pairs:
        raise ValueError(
            "'time_bands' must have at least one band (None is the whole day in one band)."
        )
    return [(_time(s, "start"), _time(e, "end")) for s, e in pairs]


def _text(v: list) -> Any:
    return _strings(np.array(v, dtype=object))


def _nullable(v: list) -> Any:
    return pd.array(v, dtype="Int32")


def transit_supply(
    network: Network,
    date: DateLike,
    time_bands: Optional[TimeBands] = None,
    by: Union[str, Sequence[str]] = ("route_id", "direction_id"),
    layover: int = 600,
) -> pd.DataFrame:
    """Supply of public transport by route and time band.

    What the timetable of a network offers on a date: for each route and
    direction (or route, or trip pattern) and each time band, the number
    of trips, the headways, the running times, the length and speed of the
    line, the vehicle-hours and vehicle-kilometres, and a planning estimate
    of the cycle time and of the vehicles needed to keep the headway. It
    reads the timetable the network routes on, so the GTFS feeds do not
    have to be read a second time with another tool.

    The trips counted are those whose service runs on ``date`` (see
    [`check_transit_availability()`][peabiru.check_transit_availability]).
    A trip belongs to the band in which it leaves its first stop, and to
    none when that time is in no band. A trip of ``frequencies.txt`` counts
    as its departures: one at the start of each of its periods and every
    headway after it, before the period's end (the table
    ``"frequencies"`` of [`transit_patterns()`][peabiru.transit_patterns]),
    each with the running time of the trip.

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].
    date : str or datetime.date
        The date, as ``"YYYY-MM-DD"`` or a date.
    time_bands : sequence of (str, str) or pandas.DataFrame, optional
        The time bands: ``(start, end)`` pairs, or a DataFrame with the
        columns ``start`` and ``end``, with times of day as ``"HH:MM"`` or
        ``"HH:MM:SS"``. A band holds its start and not its end; times can
        pass ``"24:00"``, as GTFS times do after midnight; bands must not
        overlap. ``None`` (the default) is the whole service day in one
        band: from 00:00 to 24:00, stretched to whole hours to hold every
        departure when some are outside it.
    by : str or sequence of str, default ("route_id", "direction_id")
        What a row is the supply of: ``("route_id", "direction_id")``,
        ``"route_id"`` or ``"pattern"`` (the trip patterns of
        ``transit_patterns()``).
    layover : int, default 600
        Seconds a vehicle stands at each end of a round trip, in
        ``cycle_time``.

    Returns
    -------
    pandas.DataFrame
        One row per group and band with at least one trip, by group
        (routes in the order of the network, directions 0, 1 and then
        missing; or patterns) and band:

        - ``pattern`` (with ``by="pattern"``: the pattern's number, from
          0), ``route_id`` (as in the feed), ``route_short_name``,
          ``mode`` (``"BUS"``, ``"RAIL"``, ``"SUBWAY"``, ...) and
          ``direction_id`` (with the default ``by``: 0, 1, or missing for
          the trips without one);
        - ``band`` (its position in ``time_bands``, from 1), ``band_start``
          and ``band_end`` (seconds after midnight);
        - ``trips``, ``first_departure`` and ``last_departure`` (seconds
          after midnight of the service day, above 86400 past midnight);
        - ``headway_mean`` and ``headway_max``: seconds between consecutive
          departures in the band (the mean is the last departure minus the
          first over the trips minus one); missing with fewer than two
          trips;
        - ``running_time_median``, ``running_time_p10`` and
          ``running_time_p90``: seconds from the departure from the first
          stop to the arrival at the last;
        - ``distance``: metres of the line of the trips' pattern (the
          ``shape_dist`` of its last stop in ``transit_patterns()``), the
          mean over the trips when they are of several patterns; NaN when
          the line of one of them cannot be measured;
        - ``speed_kmh``: ``distance`` over the median running time;
        - ``vehicle_hours``: hours of the trips added up; ``vehicle_km``:
          kilometres of the trips added up (NaN when ``distance`` is);
        - ``cycle_time`` (seconds), ``vehicles`` and ``cycle_assumed``: see
          the notes; ``vehicles`` is missing without a headway.

        Whole numbers are ``int32``, or the nullable ``Int32`` where they
        can be missing (``direction_id``, ``headway_max``, ``vehicles``);
        ``cycle_assumed`` is the nullable ``boolean``; text columns are of
        object dtype. A network without public transport, or a date
        without service, gives a table without rows.

    Notes
    -----
    ``cycle_time`` and ``vehicles`` are a planning formula, not a schedule.
    With ``by=("route_id", "direction_id")``, for a route with trips of
    both directions in the band, the cycle is the median running time of
    direction 0, plus that of direction 1, plus two layovers, and both
    rows have it. Where the other direction is not there (a route with one
    direction in the band, trips without ``direction_id``, or rows that
    are patterns), it is twice the row's median running time plus two
    layovers, and ``cycle_assumed`` is True: the way back is assumed to
    take as long. ``vehicles`` is ``cycle_time / headway_mean`` rounded up,
    with the row's own headway. With ``by="route_id"`` the trips of the two
    directions are in one row, their headways cannot be told apart, and
    the three columns are missing. For the vehicles the timetable itself
    needs, trip by trip, see
    [`transit_vehicles()`][peabiru.transit_vehicles].

    Where the trips of a route have no GTFS ``direction_id``, the default
    ``by`` cannot tell its two directions apart: the route has one row per
    band, with ``direction_id`` missing, that holds the trips of both
    directions. Its ``headway_mean`` and ``headway_max`` are then about
    half those of each direction, and ``vehicles`` about twice. The call
    warns once ([`SupplyDirectionWarning`][peabiru.SupplyDirectionWarning])
    with the number of routes of the result that are so; the table is the
    same with or without the warning. For those routes use
    ``by="pattern"``, whose rows are of one direction, and
    ``transit_vehicles()`` for the vehicles.

    The median and the percentiles of running times are taken from the
    sorted values without interpolation, the mean of the two neighbours
    where the quantile falls exactly between two values: what
    ``numpy.quantile(x, p, method="averaged_inverted_cdf")`` gives. They
    are whole or half seconds.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> supply = peabiru.transit_supply(network, "2019-05-13")
    >>> list(supply.columns[:8])
    ['route_id', 'route_short_name', 'mode', 'direction_id', 'band', 'band_start', 'band_end', 'trips']
    >>> bands = [("05:00", "09:00"), ("09:00", "16:00"), ("16:00", "20:00")]
    >>> peak = peabiru.transit_supply(network, "2019-05-13", time_bands=bands, layover=300)
    >>> sorted(set(peak["band"]))
    [1, 2, 3]
    """
    assert_network(network)
    day = _date(date)
    bands = _bands(time_bands)
    names = [by] if isinstance(by, str) else list(by) if isinstance(by, (list, tuple)) else None
    if names is not None and len(names) == 2 and set(names) == {"route_id", "direction_id"}:
        group = "route_direction"
    elif names == ["route_id"]:
        group = "route"
    elif names == ["pattern"]:
        group = "pattern"
    else:
        raise ValueError(
            "'by' must be (\"route_id\", \"direction_id\"), \"route_id\" or \"pattern\"."
        )
    layover = assert_count(layover, "layover")
    with core_errors("transit_supply"):
        r = _peabiru.transit_supply(network._core, day, bands, group, layover)
    note = r.pop("direction_note")
    if note is not None:
        warnings.warn(
            f'{note} Use by="pattern" for rows of one direction, and transit_vehicles() '
            "for the vehicles the timetable needs.",
            SupplyDirectionWarning, stacklevel=2,
        )
    cols: Dict[str, Any] = {}
    for name, v in r.items():
        if name in ("route_id", "route_short_name", "mode"):
            cols[name] = _text(v)
        elif name in ("direction_id", "headway_max", "vehicles"):
            cols[name] = _nullable(v)
        elif name == "cycle_assumed":
            cols[name] = pd.array(v, dtype="boolean")
        elif name in ("pattern", "band", "band_start", "band_end", "trips", "first_departure",
                      "last_departure"):
            cols[name] = _i32(v).copy()
        else:
            cols[name] = _f64(v).copy()
    return pd.DataFrame(cols)


def transit_vehicles(
    network: Network,
    date: DateLike,
    layover: int = 0,
    resolution: int = 300,
    terminal_radius: float = 0,
) -> Dict[str, pd.DataFrame]:
    """Vehicles that run the trips of a date.

    The vehicles needed to run the timetable of a network on a date, trip
    by trip: which trips each vehicle runs, how many vehicles are on a trip
    along the day, and, per route, the vehicles used, the peak, the hours
    on trips and the hours standing between trips.

    Where the trips of a route have a GTFS ``block_id``, a block is one
    vehicle. The other trips of the route are chained: a vehicle that ends
    a trip at a stop can run a later trip of the same route that leaves
    from the same stop (or from a stop within ``terminal_radius``), no
    sooner than ``layover`` after it arrived. Trips are taken by
    departure, and each is given the vehicle that has waited longest at
    its first stop, or a new one. For that way of chaining the number of
    vehicles is exact: no other assignment of the trips to vehicles that
    only leave from where they arrived uses fewer.

    Vehicles are never moved empty from one terminal to another, nor from
    a route to another, so the count is what the timetable needs without
    deadheading or interlining: a schedule with either can need fewer. A
    block of the feed that has trips of two routes counts once in each,
    and a block whose trips overlap in time takes as many vehicles as it
    needs.

    Read the count between two numbers. It is an upper bound: with
    ``terminal_radius`` 0 a vehicle is only chained where it arrived, and the
    two directions of a route often end at different stops of one terminal, so
    a feed without ``block_id`` can ask for many more vehicles than its
    operator runs. And ``peak_vehicles``, the most vehicles on a trip at one
    time, is a lower bound that no chaining goes under. The count falls as
    ``terminal_radius`` grows, with no value that suits every network: choose
    it from how far apart the terminals of the routes are, and look at how the
    count moves around the value chosen.

    As in [`transit_supply()`][peabiru.transit_supply], the trips are
    those whose service runs on ``date``, and a trip of
    ``frequencies.txt`` counts as its departures (which are chained,
    whatever its ``block_id``). The count of this function is that of the
    timetable; the ``vehicles`` of ``transit_supply()`` is a planning
    formula from the headway and the cycle time.

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].
    date : str or datetime.date
        The date, as ``"YYYY-MM-DD"`` or a date.
    layover : int, default 0
        Seconds a vehicle needs between reaching a terminal and leaving it
        on its next trip, when trips are chained. The default, 0, gives
        the fewest vehicles. Blocks of the feed are taken as they are.
    resolution : int, default 300
        Seconds between the times of the table ``"in_service"``.
    terminal_radius : float, default 0
        Metres within which two terminals of a route are one place when
        trips are chained: stops at most this far apart in a straight
        line, directly or through other terminals of the route. With 0 a
        vehicle only leaves from the stop it arrived at.

    Returns
    -------
    dict
        Three tables (``pandas.DataFrame``) by name:

        - ``"blocks"``, one row per trip of the day, by vehicle and then
          in the order the vehicle runs them: ``vehicle`` (from 1;
          numbered route by route and, within a route, by first
          departure), ``route_id``, ``block_id`` (of a vehicle that runs a
          block of the feed; ``None`` for chained trips), ``trip_id``
          (that of the template for each departure of a frequency trip),
          ``pattern`` (as in ``transit_patterns()``), ``departure`` and
          ``arrival`` (seconds after midnight of the service day),
          ``from_stop_id`` and ``to_stop_id`` (``"<feed>:<stop_id>"``) and
          ``order`` (the position of the trip in its vehicle's day, from
          1).
        - ``"in_service"``: ``route_id`` (``None`` in the rows of all
          routes together, which come last), ``time`` (every
          ``resolution`` seconds, from the multiple of it at or before the
          first departure of the day to the last one before the last
          arrival) and ``vehicles`` (trips under way at that time:
          departure <= time < arrival).
        - ``"summary"``, one row per route with trips on the date and a
          last one for all routes (``route_id`` ``None``): ``trips``,
          ``vehicles``, ``peak_vehicles`` and ``peak_time`` (the most
          trips under way at once, at any time and not only at those of
          ``"in_service"``, and the first time there are that many),
          ``vehicle_hours`` (hours on trips) and ``layover_hours`` (hours
          the vehicles stand between two of their trips).

        Whole numbers are ``int32`` (``peak_time``, which can be missing,
        is the nullable ``Int32``); text columns are of object dtype. A
        network without public transport, or a date without service,
        gives tables without rows.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> fleet = peabiru.transit_vehicles(network, "2019-05-13")
    >>> list(fleet)
    ['blocks', 'in_service', 'summary']
    >>> list(fleet["summary"].columns)
    ['route_id', 'trips', 'vehicles', 'peak_vehicles', 'peak_time', 'vehicle_hours', 'layover_hours']
    >>> near = peabiru.transit_vehicles(network, "2019-05-13", terminal_radius=300)
    >>> bool(near["summary"]["vehicles"].iloc[-1] <= fleet["summary"]["vehicles"].iloc[-1])
    True
    """
    assert_network(network)
    day = _date(date)
    layover = assert_count(layover, "layover")
    resolution = assert_count(resolution, "resolution", positive=True)
    assert_number(terminal_radius, "terminal_radius", lower=0, finite=True)
    with core_errors("transit_vehicles"):
        r = _peabiru.transit_vehicles(
            network._core, day, layover, resolution, float(terminal_radius)
        )
    b, t, s = r["blocks"], r["in_service"], r["summary"]
    return {
        "blocks": pd.DataFrame({
            "vehicle": _i32(b["vehicle"]).copy(),
            "route_id": _text(b["route_id"]),
            "block_id": _text(b["block_id"]),
            "trip_id": _text(b["trip_id"]),
            "pattern": _i32(b["pattern"]).copy(),
            "departure": _i32(b["departure"]).copy(),
            "arrival": _i32(b["arrival"]).copy(),
            "from_stop_id": _text(b["from_stop_id"]),
            "to_stop_id": _text(b["to_stop_id"]),
            "order": _i32(b["order"]).copy(),
        }),
        "in_service": pd.DataFrame({
            "route_id": _text(t["route_id"]),
            "time": _i32(t["time"]).copy(),
            "vehicles": _i32(t["vehicles"]).copy(),
        }),
        "summary": pd.DataFrame({
            "route_id": _text(s["route_id"]),
            "trips": _i32(s["trips"]).copy(),
            "vehicles": _i32(s["vehicles"]).copy(),
            "peak_vehicles": _i32(s["peak_vehicles"]).copy(),
            "peak_time": _nullable(s["peak_time"]),
            "vehicle_hours": _f64(s["vehicle_hours"]).copy(),
            "layover_hours": _f64(s["layover_hours"]).copy(),
        }),
    }
