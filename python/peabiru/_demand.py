"""A table of demand loaded on the public transport network:
assign_demand()."""

from __future__ import annotations

import math
from typing import Any, Dict, Optional

import numpy as np
import pandas as pd

from . import _peabiru
from ._assign import (
    Points,
    _is_string_column,
    _val,
    assign_departure,
    assign_mode,
    assign_n_threads,
    assign_points_input,
    check_destination_ids,
    check_max_lts,
    check_messages,
    check_speed,
    check_transit_availability_on_date,
)
from ._checks import assert_count, assert_flag, core_errors, fail_assert, unsupported
from ._network import Network, assert_network
from ._routing import Mode, Number, _f64, _i32, _street_limits, _strings

_METHODS = ["shortest", "frequency_share"]
_CAPACITY_COLUMNS = ["route_id", "direction_id", "mode", "capacity"]
_VEHICLE_MODES = ["TRAM", "SUBWAY", "RAIL", "BUS", "FERRY", "CABLE_CAR", "GONDOLA", "FUNICULAR"]


def _capacity_input(capacity: Any) -> tuple:
    """The capacity of the vehicles checked, as the engine takes it: one
    number (NaN for none) and the columns of a table (route_id, "" in the
    rows of a mode; direction_id, -1 for both directions; mode, "" in the
    rows of a route; capacity)."""
    none: tuple = (math.nan, [], [], [], [])
    if capacity is None:
        return none
    if isinstance(capacity, (bool, np.bool_)):
        fail_assert(
            "capacity",
            "Must be a positive number or a DataFrame of capacities",
            TypeError,
        )
    if isinstance(capacity, (int, float, np.integer, np.floating)):
        v = float(capacity)
        if not (math.isfinite(v) and v > 0):
            fail_assert("capacity", "Must be a positive finite number")
        return (v, [], [], [], [])
    if not isinstance(capacity, pd.DataFrame):
        fail_assert(
            "capacity",
            "Must be a positive number or a DataFrame of capacities",
            TypeError,
        )
    cols = [str(c) for c in capacity.columns]
    extra = [c for c in cols if c not in _CAPACITY_COLUMNS]
    if extra:
        fail_assert(
            "capacity",
            "Names must be a subset of {'route_id','direction_id','mode','capacity'}, but has "
            "extra elements {" + ",".join(f"'{c}'" for c in extra) + "}",
        )
    if "capacity" not in cols or not ("route_id" in cols or "mode" in cols):
        fail_assert(
            "capacity",
            "Names must include 'capacity' and one of {'route_id','mode'}",
        )
    n = len(capacity)
    if n == 0:
        fail_assert("capacity", "Must have at least 1 row")
    col = capacity["capacity"]
    if not pd.api.types.is_numeric_dtype(col) or pd.api.types.is_bool_dtype(col):
        fail_assert("capacity$capacity", "Must be of type 'numeric'", TypeError)
    value = col.to_numpy(dtype=np.float64, na_value=np.nan)
    bad = ~np.isfinite(value) | (value <= 0)
    if bad.any():
        fail_assert(
            "capacity$capacity",
            f"Must be positive finite numbers; row {int(np.flatnonzero(bad)[0]) + 1} is not",
        )

    def texts(name: str) -> list:
        if name not in cols:
            return [None] * n
        out = []
        for k, v in enumerate(capacity[name].tolist()):
            if v is None or (isinstance(v, float) and math.isnan(v)) or v is pd.NA:
                out.append(None)
                continue
            v = str(v)
            if v == "":
                fail_assert(f"capacity${name}", f"Must not be empty strings; row {k + 1} is")
            out.append(v)
        return out

    routes = texts("route_id")
    modes = [None if m is None else m.upper() for m in texts("mode")]
    for k, m in enumerate(modes):
        if m is not None and m not in _VEHICLE_MODES:
            fail_assert(
                "capacity$mode",
                "Must be a public transport mode (" + ", ".join(_VEHICLE_MODES)
                + f"); row {k + 1} is '{m}'",
            )
    directions = [-1] * n
    if "direction_id" in cols:
        d = capacity["direction_id"]
        if not (pd.api.types.is_numeric_dtype(d) or d.isna().all()) or pd.api.types.is_bool_dtype(d):
            fail_assert("capacity$direction_id", "Must be of type 'numeric'", TypeError)
        dv = d.to_numpy(dtype=np.float64, na_value=np.nan)
        for k, x in enumerate(dv):
            if math.isnan(x):
                continue
            if x not in (0.0, 1.0):
                fail_assert(
                    "capacity$direction_id", f"Must be 0, 1 or missing; row {k + 1} is not"
                )
            directions[k] = int(x)
    seen: set = set()
    for k in range(n):
        r, m = routes[k], modes[k]
        if (r is None) == (m is None):
            which = "both" if r is not None else "neither"
            raise ValueError(
                "Each row of 'capacity' must have a route_id or a mode, one of the two; "
                f"row {k + 1} has {which}."
            )
        if m is not None and directions[k] >= 0:
            raise ValueError(
                "A row of a mode in 'capacity' is for both directions: leave 'direction_id' "
                f"missing in row {k + 1}."
            )
        key = ("route", r, directions[k]) if r is not None else ("mode", m)
        if key in seen:
            raise ValueError(
                "'capacity' must have each route_id and direction_id once, and each mode "
                f"once: row {k + 1} repeats an earlier row."
            )
        seen.add(key)
    return (
        math.nan,
        [r or "" for r in routes],
        directions,
        [m or "" for m in modes],
        [float(v) for v in value],
    )


def _demand_ids(demand: pd.DataFrame, column: str, points: Points, what: str) -> np.ndarray:
    """The rows of ``points`` the ids of a column of the demand name."""
    col = demand[column]
    missing = col.isna().to_numpy(dtype=bool)
    if missing.any():
        fail_assert(f"demand${column}", "Contains missing values")
    if not _is_string_column(col):
        col = col.astype(str)
    index = {i: k for k, i in enumerate(points.ids)}
    ids = col.tolist()
    rows = np.fromiter((index.get(i, -1) for i in ids), dtype=np.int32, count=len(ids))
    unknown = rows < 0
    if unknown.any():
        names = list(dict.fromkeys(i for i, u in zip(ids, unknown) if u))
        shown = _val(names[:5]) + (f" and {len(names) - 5} more" if len(names) > 5 else "")
        raise ValueError(
            f"'demand${column}' has {len(names)} id(s) that are not in '{what}$id': {shown}."
        )
    return rows


def _demand_input(demand: Any, o: Points, d: Points) -> Dict[str, np.ndarray]:
    """The demand checked: the rows of the origins and destinations of each
    pair, and its trips."""
    if not isinstance(demand, pd.DataFrame):
        fail_assert("demand", "Must be a 'DataFrame'", TypeError)
    missing = [c for c in ("from_id", "to_id", "trips") if c not in demand.columns]
    if missing:
        fail_assert(
            "demand",
            "Names must include the elements {'from_id','to_id','trips'}, but is missing "
            "elements {" + ",".join(f"'{c}'" for c in missing) + "}",
        )
    col = demand["trips"]
    if not pd.api.types.is_numeric_dtype(col) or pd.api.types.is_bool_dtype(col):
        fail_assert("demand$trips", "Must be of type 'numeric'", TypeError)
    trips = col.to_numpy(dtype=np.float64, na_value=np.nan)
    bad = ~np.isfinite(trips) | (trips < 0)
    if bad.any():
        fail_assert(
            "demand$trips",
            "Must be finite numbers that are not negative; "
            f"row {int(np.flatnonzero(bad)[0]) + 1} is not",
        )
    rows_o = _demand_ids(demand, "from_id", o, "origins")
    rows_d = _demand_ids(demand, "to_id", d, "destinations")
    dup = pd.DataFrame({"o": rows_o, "d": rows_d}).duplicated().to_numpy()
    if dup.any():
        k = int(np.flatnonzero(dup)[0])
        raise ValueError(
            "'demand' must have each pair of 'from_id' and 'to_id' once: "
            f'"{o.ids[rows_o[k]]}" to "{d.ids[rows_d[k]]}" is there more than once '
            f"(row {k + 1}). Add the trips of the pair up first."
        )
    return {"from": rows_o, "to": rows_d, "trips": trips}


def _direction(v: list) -> Any:
    return pd.array(v, dtype="Int32")


def _text(v: list) -> Any:
    return _strings(np.array(v, dtype=object))


def assign_demand(
    network: Network,
    demand: pd.DataFrame,
    origins: pd.DataFrame,
    destinations: pd.DataFrame,
    method: str = "shortest",
    mode: Mode = ("WALK", "TRANSIT"),
    mode_egress: str = "WALK",
    departure_datetime: Optional[Any] = None,
    time_window: Number = 60,
    max_walk_time: Number = math.inf,
    max_bike_time: Number = math.inf,
    max_car_time: Number = math.inf,
    max_trip_duration: Number = 120,
    walk_speed: float = 3.6,
    bike_speed: float = 12,
    max_rides: Number = 3,
    max_lts: Number = 2,
    n_threads: Optional[Number] = math.inf,
    verbose: bool = False,
    progress: bool = True,
    wait_factor: float = 0.5,
    by_trip: bool = False,
    capacity: Optional[Any] = None,
    capacity_limit: bool = False,
) -> Dict[str, pd.DataFrame]:
    """Load a table of demand on the public transport network.

    Routes the trips of a table of demand between pairs of points and adds
    them up on what they ride: the passengers each trip pattern carries
    between consecutive stops, the boardings, alightings and transfers at
    each stop, totals per route, and what became of the demand of each
    pair.

    There are two methods. With ``method="shortest"``, the default, the
    trips of a pair are spread evenly over the departure minutes of
    the time window, and the trips of a minute all take the fastest trip
    that leaves at that minute, the one
    [`expanded_travel_time_matrix()`][peabiru.expanded_travel_time_matrix]
    reports for it. This is an all-or-nothing assignment per departure
    minute, and what it leaves out matters when reading the loads:

    - vehicles have no capacity in where the demand goes: a segment is
      loaded with every passenger whose fastest trip rides it, however
      many (``capacity`` reports where that exceeds what the vehicles
      carry, without moving anyone; with ``capacity_limit=True`` those
      who do not fit are left at the stop and go on by a later vehicle
      or another way);
    - travel times do not change with the loads: there is no crowding
      (beyond the waits of those left at a full vehicle with
      ``capacity_limit=True``);
    - passengers of a pair are not divided among lines that would serve
      them about as well. Two lines share the demand of a pair only as far
      as each is the fastest at some departure minute, so of two lines on
      the same street the loads can sit on one of them.

    Parameters
    ----------
    network : Network
        A network built with [`build_network()`][peabiru.build_network].
    demand : pandas.DataFrame
        The demand, one row per pair: ``from_id`` and ``to_id`` (ids of
        ``origins`` and of ``destinations``) and ``trips``, the trips of
        the pair that leave during the time window. Trips can be
        fractional and cannot be negative or missing; a pair with 0 trips
        is not routed. An id that is not among the points and a pair that
        is there more than once are errors.
    origins : pandas.DataFrame
        Points with columns ``id``, ``lon`` and ``lat`` (WGS 84), or a
        ``geopandas.GeoDataFrame`` of points in EPSG:4326 with an ``id``
        column, as in
        [`travel_time_matrix()`][peabiru.travel_time_matrix]. Points
        without demand cost nothing. The demand of a point with missing
        coordinates is unassigned.
    destinations : pandas.DataFrame
        Points, as ``origins`` (it can be the same table).
    method : str, default "shortest"
        How the trips are chosen: ``"shortest"``, the fastest trip of each
        departure minute by the timetable, or ``"frequency_share"``, the
        strategy of least expected time on the lines of the window, the
        demand shared among the attractive lines of each stop by
        frequency (see the notes).
    mode : str or sequence of str, default ("WALK", "TRANSIT")
        Public transport and the street mode that reaches it, as in
        [`travel_time_matrix()`][peabiru.travel_time_matrix]; a street
        mode alone is an error.
    mode_egress : str, default "WALK"
        The mode from the last stop to the destination: ``"WALK"``,
        ``"BICYCLE"`` or ``"CAR"``.
    departure_datetime : datetime.datetime
        The start of the time window. Its date and clock time are taken as
        they read, in its own time zone when it is timezone-aware.
    time_window : int, default 60
        Minutes of departures, starting at ``departure_datetime``, over
        which the trips of each pair are spread.
    max_walk_time : int or float, default math.inf
        The maximum walking time in minutes (``math.inf`` means the trip
        limit).
    max_bike_time : int or float, default math.inf
        The maximum cycling time in minutes (``math.inf`` means the trip
        limit).
    max_car_time : int or float, default math.inf
        The maximum driving time in minutes (``math.inf`` means the trip
        limit). When a trip may use public transport, the way between a point
        and its street, and the last stretch along that street, can come on
        top of this limit and of the two before it: a leg to or from a point
        far from any street may take longer.
    max_trip_duration : int, default 120
        The maximum trip duration in minutes.
    walk_speed : float, default 3.6
        Walking speed in km/h.
    bike_speed : float, default 12
        Cycling speed in km/h.
    max_rides : int, default 3
        The maximum number of public transport rides. At most 8 with
        ``method="frequency_share"``.
    max_lts : int, default 2
        The highest level of traffic stress (1 to 4) a cyclist will ride on,
        the parts of the streets at the origin and the destination included
        (a part above it is walked).
    n_threads : int or math.inf, default math.inf
        The number of threads; ``math.inf`` (or ``None``) uses all cores.
        The tables do not depend on it.
    verbose : bool, default False
        Only checked; it has no effect.
    progress : bool, default True
        Only checked; peabiru prints no progress counter.
    wait_factor : float, default 0.5
        For ``method="frequency_share"``: the expected wait for the first
        vehicle of lines that together pass every ``h`` minutes is
        ``wait_factor * h`` (after the 60 s of every boarding). The
        default 0.5 is that of vehicles evenly spaced and travellers who
        reach the stop at any moment; 1 is that of vehicles that come at
        random. It must be positive, and any value but 0.5 is an error
        with ``method="shortest"``, which reads the waits from the
        timetable.
    by_trip : bool, default False
        Whether to add the table ``"trips"``, the load of each trip (see
        the notes). ``True`` is an error with
        ``method="frequency_share"``, which shares the passengers of a
        stop among lines by their frequencies and puts none on a given
        trip.
    capacity : float or pandas.DataFrame, optional
        The passengers a vehicle carries, to report the load against it
        (see the notes): one positive number for every route, or a table
        with ``capacity`` and, on each row, either ``route_id`` (with
        ``direction_id`` 0 or 1, or missing for both directions) or
        ``mode`` (``"BUS"``, ``"SUBWAY"``, ``"RAIL"``, ``"TRAM"``,
        ``"FERRY"``, ``"CABLE_CAR"``, ``"GONDOLA"``, ``"FUNICULAR"``;
        upper or lower case). A row of a route and direction comes before one of the
        route, which comes before one of its mode. A ``route_id`` that is
        not a route of the network, a capacity that is not a positive
        number and a key that is in the table twice are errors. ``None``,
        the default, adds nothing and changes nothing.
    capacity_limit : bool, default False
        Whether ``capacity`` is a limit (see the notes): a traveller who
        does not fit in a vehicle is left at the stop and waits for a
        later vehicle or goes another way. ``True`` needs ``capacity``
        and is an error with ``method="frequency_share"``, which puts no
        passenger on a given vehicle.

    Returns
    -------
    dict of pandas.DataFrame
        Four tables (five with ``by_trip=True``). Passengers are in the
        unit of ``trips`` (trips in the time window), as ``float64``:

        - ``"segments"``, one row per trip pattern and pair of consecutive
          stops of it with passengers, by pattern and position:
          ``pattern`` and ``stop_sequence`` (the pattern and the position
          in it of the stop the segment starts at, as in the table
          ``"pattern_stops"`` of
          [`transit_patterns()`][peabiru.transit_patterns]; the segment
          ends at the next stop), ``route_id``, ``direction_id``,
          ``from_stop_id`` and ``to_stop_id`` (``feed_id:stop_id``) and
          ``load``, the passengers on board between the two stops, all
          the departures of the window together.
        - ``"stops"``, one row per stop where someone boards or alights,
          in the order of the stops of the network: ``stop_id``
          (``feed_id:stop_id``), ``boardings``, ``alightings``,
          ``transfers_in`` (the boardings that follow another ride, at
          this stop or after a walk from another) and ``first_boardings``
          (the boardings of the first ride of a trip).
        - ``"routes"``, one row per route and direction with boardings,
          routes in the order of the network: ``route_id``,
          ``direction_id``, ``boardings``, ``passenger_km`` (each load
          times the length of its segment, from ``shape_dist`` of
          ``"pattern_stops"``; missing when a pattern with passengers has
          no ``shape_dist``), ``passenger_hours`` (passengers times the
          hours they ride), ``max_load`` (the largest load between two
          consecutive stops, the patterns of the route and direction
          added up where they run between the same two stops) and
          ``max_load_from_stop_id`` and ``max_load_to_stop_id``, the two
          stops of it.
        - ``"pairs"``, one row per row of ``demand``, in its order:
          ``from_id``, ``to_id``, ``trips``, ``assigned`` (the trips
          loaded on public transport), ``direct`` (the trips of the
          departure minutes whose fastest trip rides no vehicle: the
          access mode all the way; they load nothing), ``unassigned``
          (the trips of the minutes without a trip within the limits),
          and, as means over the assigned trips, in minutes,
          ``travel_time`` (door to door), ``rides`` (vehicles boarded),
          ``wait_time`` (at stops, the first boarding included),
          ``walk_time`` (on the streets: to the first stop, between stops
          and from the last one) and ``ride_time`` (in vehicles). The
          five are missing where nothing is assigned, and ``travel_time``
          is the sum of the last three. With ``method="frequency_share"``
          all the trips of a pair are in one of ``assigned``, ``direct``
          and ``unassigned``, and the five are the expected values of the
          strategy of the pair.
        - ``"trips"``, with ``by_trip=True``: one row per trip and pair of
          consecutive stops of its pattern with passengers, by pattern,
          trip (in the order of the table ``"trips"`` of
          [`transit_patterns()`][peabiru.transit_patterns]), period and
          position: ``pattern``, ``route_id``, ``direction_id`` (of the
          trip), ``trip_id`` (as in ``transit_patterns()``: a trip is
          named by ``pattern`` and ``trip_id`` together),
          ``frequency_start`` (for a frequency-based trip, the start of
          the period in seconds after midnight, as ``start`` in the table
          ``"frequencies"``; missing for a trip of the timetable),
          ``stop_sequence``, ``from_stop_id``, ``to_stop_id``,
          ``departure`` (when the trip leaves ``from_stop_id``, as
          ``departure`` in the table ``"stop_times"``: seconds after
          midnight of the service day or, for a frequency-based trip,
          after the start of each vehicle) and ``load``, the passengers on
          board between the two stops (on all the vehicles of the period
          together, for a frequency-based trip).

        With ``capacity``, ``"segments"`` and ``"trips"`` end with
        ``capacity`` (the passengers that the vehicles carrying the load
        can carry) and ``load_factor`` (``load / capacity``), and
        ``"routes"`` with ``max_load_factor`` (the largest, over the pairs
        of consecutive stops of the route and direction, of the load of
        its patterns there over their capacity there),
        ``max_load_factor_from_stop_id`` and
        ``max_load_factor_to_stop_id``. They are missing for a route
        without a capacity. ``"stops"``, ``"pairs"`` and the other columns
        do not change.

        With ``capacity_limit=True`` the loads are those that fit, and
        ``"segments"``, ``"stops"``, ``"routes"`` and ``"trips"`` end with
        ``denied_boardings``, the boardings refused for lack of room (at
        the first stop of the segment, at the stop, by the vehicles of the
        route, by the trip; a traveller refused twice counts twice), and
        ``denied_travellers``, the travellers refused there, each counted
        once however many vehicles refused it (at most
        ``denied_boardings``; a traveller refused at two stops counts at
        both stops, and once in ``"pairs"``), and ``"pairs"`` with ``denied`` (the trips refused at least once),
        ``not_served`` (those that then could not arrive within
        ``max_trip_duration``, part of ``assigned``) and ``extra_time``
        (the mean minutes the trips served took beyond their trip without
        the limit). The five times of ``"pairs"`` are then means over the
        trips served, as travelled.

        The tables add up: for each pair, ``assigned + direct +
        unassigned`` is its ``trips``; the ``first_boardings`` of all
        stops are the ``assigned`` of all pairs; the boardings of the
        stops, of the routes and the alightings have the same total; and
        along a pattern the load after a stop is the load before it plus
        the passengers who board that pattern there less those who
        alight. Sums of floating-point numbers, they hold to about 1e-9
        of the totals. ``direction_id`` and ``frequency_start`` are the
        nullable ``Int32``, ``pattern``, ``stop_sequence`` and
        ``departure`` are ``int32``, and text columns are of object dtype.

    Notes
    -----
    A trip that takes as long by the access mode alone as by public
    transport counts as ``direct``. Of two trips by public transport that
    arrive at the same time, the one the search of the expanded matrix
    keeps is loaded.

    On a network with frequency-based trips (``frequencies.txt``) there
    are no random draws, so no ``seed``: a vehicle of such a trip is
    boarded after its expected wait, half a headway, as
    [`trip_options()`][peabiru.trip_options] and
    [`detailed_itineraries()`][peabiru.detailed_itineraries] board it
    (with ``exact_times``, at its next departure). The wait is in
    ``wait_time`` and in ``travel_time``.

    The loads of ``"segments"`` join to the stops of each pattern, with
    their times in ``"stop_times"``, by ``pattern`` and
    ``stop_sequence``::

        tables = peabiru.transit_patterns(network)
        loads = tables["pattern_stops"].merge(
            result["segments"], on=["pattern", "stop_sequence"], how="left")

    Each origin is searched once for all its destinations, so the time
    grows with the number of origins with demand rather than with the
    number of pairs.

    **The load of each trip.** With ``by_trip=True`` (method
    ``"shortest"`` only) the result has a fifth table, ``"trips"``: the
    passengers on each trip between consecutive stops, to see which
    vehicle runs full and not only which line. A trip of the timetable is
    one vehicle. A frequency-based trip (``frequencies.txt``) is a
    template that vehicles repeat during each period of that file, and the
    search boards it at an expected time rather than on a given vehicle:
    its rows are per period (``frequency_start``), all the vehicles of the
    period that the trips of the window ride together, and the load per
    vehicle is not known. A ride is put on the first trip of its pattern
    (and period) that runs on the date with its times, as the ride details
    of [`detailed_itineraries()`][peabiru.detailed_itineraries] name it.
    Summed over the trips, the loads are those of ``"segments"`` (to about
    1e-9); the other tables are the same with and without ``by_trip``.

    **Sharing the demand among lines by frequency.** With
    ``method="frequency_share"`` the service of the time window is read as
    lines with frequencies, and a traveller follows a strategy instead of
    a trip (Spiess and Florian, 1989):

    - each trip pattern with departures in the time window is a line. Its
      frequency is the number of its trips that leave their first stop in
      the window (as [`transit_supply()`][peabiru.transit_supply] counts
      them) over the length of the window, and its times between stops
      are the means of those of these trips. A trip of
      ``frequencies.txt`` counts, for each of its periods, the part of
      the period inside the window over its headway. A pattern without
      departures in the window is not there;
    - at a stop, a traveller boards the first vehicle to come of a set of
      attractive lines: the set that makes the expected time to the
      destination least. The line with the shortest time from the stop is
      always in it; another is when riding it takes less than the
      expected time, wait included, of the better ones together. The
      wait is 60 s, as at every boarding of the other method, plus
      ``wait_factor`` times the headway of the lines of the set together;
      with the default 0.5, half of it, the wait with which the other
      method boards a frequency-based trip. The passengers at the stop
      are shared among the lines of the set in proportion to their
      frequencies;
    - the streets are those of the other method, within the same limits:
      ``mode`` from the origin to one stop (the one of least expected
      time), a walk from a stop to another between two rides,
      ``mode_egress`` from the last stop, and at most ``max_rides``
      rides;
    - all the trips of a pair follow one strategy, so a pair is
      ``assigned`` whole, or ``direct`` when the access mode all the way
      takes no longer than the expected time of the best strategy, or
      ``unassigned`` when neither is within ``max_trip_duration``, which
      limits the expected time. The times and rides of ``"pairs"`` are
      the expected values of the strategy.

    Each destination is worked out once for all its origins, so with this
    method the time grows with the number of destinations with demand.

    The departure times within the window play no part, only how many
    departures there are. ``"shortest"`` suits a service with few
    departures, which travellers look up before leaving, and transfers
    that are timed: it loads each departure minute on the trip the
    timetable gives. ``"frequency_share"`` suits frequent lines that run
    in parallel, where travellers go to the stop and take what comes
    first: it shares the demand among them, where ``"shortest"`` shares
    it only as far as each line is the fastest at some minute. A line
    with two departures in an hour is for it a line every 30 minutes, and
    a connection that the timetable holds is a wait of half a headway
    like any other. Neither method moves passengers for crowding; only
    ``capacity_limit=True`` (method ``"shortest"``) moves those who do not
    fit in a vehicle.

    **Load against capacity.** With ``capacity``, where the demand goes
    does not change: the loads are what travellers would choose with room
    for all, and a ``load_factor`` above 1 says where they would not fit.
    Nobody is left at the stop, sent to another line or slowed down
    (unless ``capacity_limit=True``, below). The
    capacity of a row is the vehicle capacity times the vehicles the load
    is spread over:

    - with ``method="shortest"``, on a segment, the vehicles of the
      pattern that leave its first stop between the first and the last
      vehicle with passengers there, those in between without passengers
      included. A row of ``"trips"`` of the timetable is one vehicle. The
      vehicles of a period of a frequency-based trip are one per headway
      from the start of the period, and a passenger boarded at an
      expected time is on the vehicle of the headway its departure falls
      in: the period counts its vehicles from the first to the last with
      passengers there, those in between included, a whole number (the
      same with ``capacity_limit=True``). With ``capacity`` the trips are followed
      as with ``by_trip=True``, which takes a little more time and
      memory;
    - with ``method="frequency_share"``, on every segment of a pattern,
      its departures in the window as its frequency counts them.

    A segment whose vehicles include one without a capacity has the
    columns missing, never zero.

    **Capacity as a limit.** With ``capacity_limit=True`` (method
    ``"shortest"``) a vehicle takes no more than its capacity, and the
    others are left at the stop:

    - the trips are first loaded as without the limit. The vehicles are
      then followed in time order: at each departure from a stop, the
      passengers on board keep their places, and the room left goes to
      those who want to board in the order they reached the stop; those
      who reached it at the same time share it in proportion to their
      number;
    - those left behind go on from that stop at that time by the fastest
      trip the timetable then offers, never on a vehicle that refused
      them: a later vehicle of the same line, another line (a walk to
      another stop included), or a walk to the destination; at most
      ``max_rides`` vehicles in the whole trip. They do not foresee
      crowding, and can be refused again. Those who cannot arrive within
      ``max_trip_duration`` of their departure are ``not_served`` (the
      rides they made stay in the loads);
    - a trip of the timetable is one vehicle. The vehicles of a period of
      a frequency-based trip are counted one per headway from the start
      of the period, and a passenger boarded at an expected time is on
      the vehicle of the headway its departure falls in; there a boarding
      is decided at its own time, when the vehicle has room on every
      segment of the ride, and the next vehicle of the line comes a
      headway later, the vehicles ``capacity`` counts;
    - vehicles without a capacity take everyone.

    Every boarding comes after the moment it is decided, so one pass in time
    order gives the result: it does not depend on ``n_threads``. When nobody
    is refused, the tables are those without the limit with the new columns
    at 0. Otherwise they are added up again
    one departure minute at a time, so the loads of the pairs never refused
    can differ from those without the limit in the last digits. The time
    grows with the travellers refused, each of whom is routed again (those
    refused at the same stop and time together).

    References
    ----------
    Spiess, H. and Florian, M. (1989). Optimal strategies: a new
    assignment model for transit networks. *Transportation Research Part
    B: Methodological*, 23(2), 83-102.
    <https://doi.org/10.1016/0191-2615(89)90034-9>

    Examples
    --------
    >>> import datetime as dt
    >>> import pandas as pd
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> points = peabiru.sample_points()
    >>> demand = pd.DataFrame({
    ...     "from_id": points["id"].iloc[:12].to_numpy(),
    ...     "to_id": points["id"].iloc[12:24].to_numpy(),
    ...     "trips": 10.0,
    ... })
    >>> result = peabiru.assign_demand(
    ...     network, demand, points, points,
    ...     departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    ...     time_window=30,
    ...     n_threads=2,
    ... )
    >>> list(result)
    ['segments', 'stops', 'routes', 'pairs']
    >>> pairs = result["pairs"]
    >>> bool(((pairs["assigned"] + pairs["direct"] + pairs["unassigned"]
    ...        - pairs["trips"]).abs() < 1e-9).all())
    True

    The same demand shared among the attractive lines by frequency:

    >>> shared = peabiru.assign_demand(
    ...     network, demand, points, points,
    ...     method="frequency_share",
    ...     departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    ...     time_window=30,
    ...     n_threads=2,
    ... )
    >>> list(shared["segments"].columns) == list(result["segments"].columns)
    True

    The load of each trip, summed over the trips, is that of the segments:

    >>> by_trip = peabiru.assign_demand(
    ...     network, demand, points, points,
    ...     departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    ...     time_window=30,
    ...     by_trip=True,
    ...     n_threads=2,
    ... )
    >>> list(by_trip)
    ['segments', 'stops', 'routes', 'pairs', 'trips']
    >>> sums = by_trip["trips"].groupby(["pattern", "stop_sequence"])["load"].sum()
    >>> bool((abs(sums.to_numpy() - result["segments"]["load"].to_numpy()) < 1e-9).all())
    True

    The load against vehicles of 80 passengers, the fullest segments first:

    >>> loaded = peabiru.assign_demand(
    ...     network, demand, points, points,
    ...     departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    ...     time_window=30,
    ...     capacity=80,
    ...     n_threads=2,
    ... )
    >>> seg = loaded["segments"]
    >>> bool((seg["load_factor"] == seg["load"] / seg["capacity"]).all())
    True
    >>> fullest = seg.sort_values("load_factor", ascending=False)

    The capacity as a limit, on smaller vehicles: no load above it, and
    the boardings refused where vehicles were full:

    >>> limited = peabiru.assign_demand(
    ...     network, demand, points, points,
    ...     departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    ...     time_window=30,
    ...     capacity=2,
    ...     capacity_limit=True,
    ...     n_threads=2,
    ... )
    >>> bool((limited["segments"]["load_factor"] <= 1 + 1e-9).all())
    True
    >>> p = limited["pairs"]
    >>> bool((p["not_served"] <= p["denied"]).all())
    True
    """
    o = assign_points_input(origins, "origins")
    d = assign_points_input(destinations, "destinations")
    check_destination_ids(d)
    if not isinstance(method, str):
        fail_assert("method", "Must be of type 'string'", TypeError)
    if method not in _METHODS:
        raise ValueError(
            f"'method' must be \"shortest\" or \"frequency_share\", not \"{method}\"."
        )
    if (
        isinstance(wait_factor, bool)
        or not isinstance(wait_factor, (int, float, np.integer, np.floating))
    ):
        fail_assert("wait_factor", "Must be of type 'number'", TypeError)
    if not (math.isfinite(wait_factor) and wait_factor > 0):
        fail_assert("wait_factor", "Must be a positive number")
    if method == "shortest" and wait_factor != 0.5:
        raise ValueError(
            "'wait_factor' is an argument of method = \"frequency_share\": with "
            "method = \"shortest\" the waits are those of the timetable. Leave it at 0.5."
        )
    assert_flag(by_trip, "by_trip")
    if method == "frequency_share" and by_trip:
        raise ValueError(
            "'by_trip' is an argument of method = \"shortest\": with method = "
            "\"frequency_share\" the passengers of a stop are shared among lines by their "
            "frequencies, and no passenger is on a given trip."
        )
    cap = _capacity_input(capacity)
    assert_flag(capacity_limit, "capacity_limit")
    if capacity_limit and method == "frequency_share":
        raise ValueError(
            "'capacity_limit' is an argument of method = \"shortest\": with method = "
            "\"frequency_share\" the passengers of a stop are shared among lines by their "
            "frequencies, and no passenger is on a given vehicle."
        )
    if capacity_limit and capacity is None:
        raise ValueError(
            "'capacity_limit' limits the loads to the capacity of the vehicles: give "
            "'capacity'."
        )
    dem = _demand_input(demand, o, d)
    mode_list = assign_mode(mode, mode_egress)
    if not mode_list.transit:
        unsupported(
            f"An assignment by {mode_list.direct_modes} alone (the demand is loaded on public "
            "transport: add \"TRANSIT\" to 'mode')"
        )
    departure = assign_departure(departure_datetime, mode_list)

    assert_network(network)
    check_transit_availability_on_date(network, departure)

    lim = _street_limits(
        max_walk_time, max_bike_time, max_car_time, walk_speed, bike_speed,
        max_trip_duration, mode_list,
    )
    time_window = assert_count(time_window, "time_window", positive=True)
    check_speed(walk_speed, "walk")
    check_speed(bike_speed, "bike")
    max_rides = assert_count(max_rides, "max_rides", positive=True)
    if method == "frequency_share" and max_rides > 8:
        raise ValueError(
            "'max_rides' must be at most 8 with method = \"frequency_share\", "
            f"not {max_rides}."
        )
    max_lts = check_max_lts(max_lts)
    threads = assign_n_threads(n_threads)
    check_messages(verbose, progress)

    with core_errors("assign_demand"):
        r = _peabiru.assign_demand(
            network._core, o.lat_bytes(), o.lon_bytes(), d.lat_bytes(), d.lon_bytes(),
            dem["from"].tobytes(), dem["to"].tobytes(), dem["trips"].tobytes(),
            method, mode_list.access_mode, mode_list.transit_mode, mode_list.egress_mode,
            departure.yyyymmdd, departure.seconds, time_window,
            lim["walk"], lim["bike"], lim["car"], lim["trip"],
            float(walk_speed), float(bike_speed), max_rides, max_lts, threads,
            float(wait_factor), bool(by_trip), *cap, bool(capacity_limit),
        )

    def num(b: bytes) -> np.ndarray:
        return _f64(b).copy()

    s = r["segments"]
    segments = pd.DataFrame({
        "pattern": _i32(s["pattern"]).copy(),
        "route_id": _text(s["route_id"]),
        "direction_id": _direction(s["direction_id"]),
        "stop_sequence": _i32(s["stop_sequence"]).copy(),
        "from_stop_id": _text(s["from_stop_id"]),
        "to_stop_id": _text(s["to_stop_id"]),
        "load": num(s["load"]),
    })
    if "capacity" in s:
        segments["capacity"] = num(s["capacity"])
        segments["load_factor"] = num(s["load_factor"])
    if "denied_boardings" in s:
        segments["denied_boardings"] = num(s["denied_boardings"])
    if "denied_travellers" in s:
        segments["denied_travellers"] = num(s["denied_travellers"])
    s = r["stops"]
    stops = pd.DataFrame({
        "stop_id": _text(s["stop_id"]),
        "boardings": num(s["boardings"]),
        "alightings": num(s["alightings"]),
        "transfers_in": num(s["transfers_in"]),
        "first_boardings": num(s["first_boardings"]),
    })
    if "denied_boardings" in s:
        stops["denied_boardings"] = num(s["denied_boardings"])
    if "denied_travellers" in s:
        stops["denied_travellers"] = num(s["denied_travellers"])
    s = r["routes"]
    routes = pd.DataFrame({
        "route_id": _text(s["route_id"]),
        "direction_id": _direction(s["direction_id"]),
        "boardings": num(s["boardings"]),
        "passenger_km": num(s["passenger_km"]),
        "passenger_hours": num(s["passenger_hours"]),
        "max_load": num(s["max_load"]),
        "max_load_from_stop_id": _text(s["max_load_from_stop_id"]),
        "max_load_to_stop_id": _text(s["max_load_to_stop_id"]),
    })
    if "max_load_factor" in s:
        routes["max_load_factor"] = num(s["max_load_factor"])
        routes["max_load_factor_from_stop_id"] = _text(s["max_load_factor_from_stop_id"])
        routes["max_load_factor_to_stop_id"] = _text(s["max_load_factor_to_stop_id"])
    if "denied_boardings" in s:
        routes["denied_boardings"] = num(s["denied_boardings"])
    if "denied_travellers" in s:
        routes["denied_travellers"] = num(s["denied_travellers"])
    s = r["pairs"]
    pairs = pd.DataFrame({
        "from_id": _strings(o.ids[_i32(s["from"])]),
        "to_id": _strings(d.ids[_i32(s["to"])]),
        "trips": num(s["trips"]),
        "assigned": num(s["assigned"]),
        "direct": num(s["direct"]),
        "unassigned": num(s["unassigned"]),
        "travel_time": num(s["travel_time"]),
        "rides": num(s["rides"]),
        "wait_time": num(s["wait_time"]),
        "walk_time": num(s["walk_time"]),
        "ride_time": num(s["ride_time"]),
    })
    if "denied" in s:
        pairs["denied"] = num(s["denied"])
        pairs["not_served"] = num(s["not_served"])
        pairs["extra_time"] = num(s["extra_time"])
    out = {"segments": segments, "stops": stops, "routes": routes, "pairs": pairs}
    if "trips" in r:
        s = r["trips"]
        out["trips"] = pd.DataFrame({
            "pattern": _i32(s["pattern"]).copy(),
            "route_id": _text(s["route_id"]),
            "direction_id": _direction(s["direction_id"]),
            "trip_id": _text(s["trip_id"]),
            "frequency_start": _direction(s["frequency_start"]),
            "stop_sequence": _i32(s["stop_sequence"]).copy(),
            "from_stop_id": _text(s["from_stop_id"]),
            "to_stop_id": _text(s["to_stop_id"]),
            "departure": _i32(s["departure"]).copy(),
            "load": num(s["load"]),
        })
        if "capacity" in s:
            out["trips"]["capacity"] = num(s["capacity"])
            out["trips"]["load_factor"] = num(s["load_factor"])
        if "denied_boardings" in s:
            out["trips"]["denied_boardings"] = num(s["denied_boardings"])
        if "denied_travellers" in s:
            out["trips"]["denied_travellers"] = num(s["denied_travellers"])
    return out
