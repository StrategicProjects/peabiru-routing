"""locate_facilities() and floating_catchment(): facility location on the
travel times of a network."""

from __future__ import annotations

import math
import warnings
from typing import Any, Dict, NamedTuple, Optional, Tuple

import numpy as np
import pandas as pd

from . import _peabiru
from ._assign import assign_decay_function, assign_n_threads, assign_points_input
from ._checks import (
    assert_count, assert_flag, assert_integerish, assert_number, assert_string, core_errors, scalar,
)
from ._network import assert_network
from ._routing import _f64, _i32, _strings, travel_time_matrix

MODELS = ("max_cover", "set_cover", "p_median", "p_center")
_NA = np.iinfo(np.int32).min


class _FacilityLocation(NamedTuple):
    sites: pd.DataFrame
    candidates: pd.DataFrame
    demand: pd.DataFrame
    summary: Dict[str, Any]


class FacilityLocation(_FacilityLocation):
    """The result of [`locate_facilities()`][peabiru.locate_facilities].
    Unpacks as a tuple of its first four parts.

    Attributes
    ----------
    sites : pandas.DataFrame
        The new sites, one row each, ordered by what each adds: ``id``
        (with ``lon`` and ``lat`` when the candidates have them),
        ``order`` (from 1), ``marginal`` (demand newly covered, or by how
        much the objective falls) and ``cumulative`` (demand covered so
        far, existing facilities included, or the objective so far).
    candidates : pandas.DataFrame
        One row per candidate: ``id``, ``potential`` (what it would add as
        the only new facility; for the covering models, the demand not
        covered today that it would cover alone) and ``chosen``.
    demand : pandas.DataFrame
        One row per demand point: ``id``, ``demand`` (its weight),
        ``facility_id`` and ``travel_time`` (the nearest open facility,
        existing or new, and the minutes to it; missing when it reaches
        none) and ``covered`` (within the cutoff of a facility; for
        ``"p_median"`` and ``"p_center"``, whether it reaches one). With
        ``capacity``, also ``served``: the share of its demand served.
    summary : dict
        ``model``, ``n_sites``, ``objective_before`` (existing facilities
        only), ``objective_greedy``, ``objective``, ``covered_before`` and
        ``covered`` (covering models; otherwise ``None``),
        ``upper_bound`` (``"max_cover"``; otherwise ``None``: no choice of
        ``n_facilities`` sites covers more demand than this, so
        ``covered / upper_bound`` is a floor on the share of the optimum
        reached), ``total_demand``, ``unservable_demand`` (demand no site can serve)
        and ``n_swaps``.
    flows : pandas.DataFrame or None
        Only with ``capacity`` (otherwise ``None``), and not part of the
        tuple: who serves whom, one row per pair of demand point and
        facility with demand served between them: ``demand_id``,
        ``facility_id`` and ``served`` (in the unit of the demand).
        Existing facilities are included, and the facilities opened at
        the same site are added up.
    """

    flows: Optional[pd.DataFrame]

    def __new__(
        cls,
        sites: pd.DataFrame,
        candidates: pd.DataFrame,
        demand: pd.DataFrame,
        summary: Dict[str, Any],
        flows: Optional[pd.DataFrame] = None,
    ) -> "FacilityLocation":
        self = super().__new__(cls, sites, candidates, demand, summary)
        self.flows = flows
        return self


class BudgetAllocation(NamedTuple):
    """The result of [`allocate_budget()`][peabiru.allocate_budget].
    Unpacks as a tuple.

    Attributes
    ----------
    steps : pandas.DataFrame
        One row per facility, in the order they are given: ``order``
        (from 1), ``group``, ``marginal``, ``covered`` (the demand covered
        in all the groups after it, what was covered before included) and
        ``lowest_share`` (the lowest share covered among the groups after
        it; NaN without ``groups``). The first ``k`` rows are the answer
        for a budget of ``k``.
    groups : pandas.DataFrame
        One row per group: ``group``, ``units`` (how many facilities it
        gets), ``gained``, ``covered``, ``share`` (NaN without
        ``groups``) and ``priority`` (the order in which the groups get
        their first facility: 1 for the first group to receive one,
        missing for a group that gets none).
    """

    steps: pd.DataFrame
    groups: pd.DataFrame


class FloatingCatchment(NamedTuple):
    """The result of [`floating_catchment()`][peabiru.floating_catchment].
    Unpacks as a tuple.

    Attributes
    ----------
    demand : pandas.DataFrame
        One row per demand point: ``id``, ``demand`` (its weight) and
        ``accessibility`` (supply per unit of demand).
    supply : pandas.DataFrame
        One row per facility: ``id``, ``supply``, ``catchment_demand``
        (the weighted demand in its catchment) and ``ratio`` (supply
        divided by that demand; 0 when the catchment holds no demand).
    """

    demand: pd.DataFrame
    supply: pd.DataFrame


class _Table(NamedTuple):
    ids: np.ndarray
    df: pd.DataFrame
    coords: bool


def _points(df: Any, name: str, routed: bool) -> _Table:
    """The ids of a set of points; with their coordinates checked when
    they are to be routed."""
    if routed:
        p = assign_points_input(df, name)
        return _Table(p.ids, p.df, True)
    if not isinstance(df, pd.DataFrame):
        raise TypeError(f"'{name}' must be a 'DataFrame'.")
    if "id" not in df.columns:
        raise ValueError(f"Assertion on '{name}' failed: Names must include the element 'id'.")
    ids = np.array(df["id"].astype(str).tolist(), dtype=object)
    if pd.Series(ids).duplicated().any():
        raise ValueError(f"`{name}` must not contain duplicated ids.")
    return _Table(ids, df, "lon" in df.columns and "lat" in df.columns)


def _weights(t: _Table, colname: Any, name: str, arg: str) -> np.ndarray:
    """The weight column of a table, or 1 per row without one."""
    assert_string(colname, arg, none_ok=True)
    if colname is None:
        return np.ones(len(t.ids), dtype=np.float64)
    colname = str(scalar(colname))
    if colname not in t.df.columns:
        raise ValueError(f"'{name}' has no column '{colname}' (the {arg} argument).")
    col = t.df[colname]
    if not pd.api.types.is_numeric_dtype(col) or pd.api.types.is_bool_dtype(col):
        raise TypeError(f"Assertion on '{name}${colname}' failed: Must be of type 'numeric'.")
    w = col.to_numpy(dtype=np.float64, na_value=np.nan)
    if not np.isfinite(w).all() or (w < 0).any():
        raise ValueError(
            f"Assertion on '{name}${colname}' failed: Must be finite and not negative, "
            "with no missing values."
        )
    return w


def _capacity(
    capacity: Any, existing: Optional[_Table], candidates: _Table, model: str
) -> np.ndarray:
    """The capacity of every site of the table (the existing facilities,
    then the candidates) from a number or a column name; empty for None."""
    if capacity is None:
        return np.empty(0, dtype=np.float64)
    if model != "max_cover":
        raise ValueError(
            f"Assertion on 'capacity' failed: Must be None when model is {model} "
            "(only max_cover has capacities)."
        )
    tables = [("existing", existing), ("candidates", candidates)]
    if isinstance(capacity, str):
        parts = []
        for name, t in tables:
            if t is None:
                continue
            x = _weights(t, capacity, name, "capacity")
            if (x <= 0).any():
                raise ValueError(
                    f"Assertion on '{name}${capacity}' failed: Must be greater than 0."
                )
            parts.append(x)
        return np.concatenate(parts)
    assert_number(capacity, "capacity", lower=0, finite=True)
    value = float(scalar(capacity))
    if value <= 0:
        raise ValueError("Assertion on 'capacity' failed: Must be greater than 0.")
    return np.full(sum(len(t.ids) for _, t in tables if t is not None), value)


def _percentile(percentile: Any) -> int:
    values = assert_integerish(percentile, "percentile", lower=1, upper=99, min_len=1, max_len=1)
    assert values is not None
    return values[0]


def _pairs(
    network: Any,
    rows: _Table,
    cols: _Table,
    travel_times: Any,
    percentile: Any,
    max_trip_duration: int,
    routing: Dict[str, Any],
    function: str,
) -> Tuple[bytes, bytes, bytes]:
    """The reachable pairs (row, column, minutes) of the table the models
    work on: from `travel_times` when given, else routed."""
    if travel_times is None:
        sites = pd.DataFrame(
            {"id": cols.ids, "lon": cols.df["lon"].to_numpy(), "lat": cols.df["lat"].to_numpy()}
        )
        with warnings.catch_warnings():
            # the points were checked (and warned about) already
            warnings.filterwarnings("ignore", message=".*missing lon/lat.*")
            warnings.filterwarnings("ignore", message=".*forcefully cast.*")
            travel_times = travel_time_matrix(
                network, rows.df, sites, percentiles=percentile,
                max_trip_duration=max_trip_duration, **routing,
            )
        column = [c for c in travel_times.columns if c.startswith("travel_time")][0]
    else:
        if not isinstance(travel_times, pd.DataFrame):
            raise TypeError("'travel_times' must be a 'DataFrame'.")
        column = f"travel_time_p{percentile:02d}"
        if column not in travel_times.columns:
            column = "travel_time"
        if column not in travel_times.columns and "distance" in travel_times.columns:
            column = "distance"
        missing = [c for c in ("from_id", "to_id", column) if c not in travel_times.columns]
        if missing:
            raise ValueError(
                "'travel_times' must have the columns 'from_id', 'to_id' and "
                f"'travel_time_p{percentile:02d}' (or 'travel_time'); missing: "
                + ", ".join(f"'{c}'" for c in missing)
                + "."
            )
    row_of = pd.Series(np.arange(len(rows.ids)), index=pd.Index(rows.ids, dtype=object))
    col_of = pd.Series(np.arange(len(cols.ids)), index=pd.Index(cols.ids, dtype=object))
    i = travel_times["from_id"].astype(object).map(row_of).to_numpy(dtype=np.float64, na_value=np.nan)
    j = travel_times["to_id"].astype(object).map(col_of).to_numpy(dtype=np.float64, na_value=np.nan)
    t = pd.to_numeric(travel_times[column], errors="coerce").to_numpy(
        dtype=np.float64, na_value=np.nan
    )
    keep = np.isfinite(i) & np.isfinite(j) & np.isfinite(t)
    if len(travel_times) > 0 and not (np.isfinite(i) & np.isfinite(j)).any():
        raise ValueError(
            f"{function}(): no row of 'travel_times' joins a demand point ('from_id') "
            "to a site ('to_id')."
        )
    return (
        i[keep].astype(np.int32).tobytes(),
        j[keep].astype(np.int32).tobytes(),
        np.ascontiguousarray(t[keep]).tobytes(),
    )


def _check_source(network: Any, travel_times: Any, routing: Dict[str, Any], function: str) -> bool:
    """Whether the travel times are to be routed."""
    if travel_times is not None:
        if routing:
            raise TypeError(
                f"{function}() got routing arguments with 'travel_times': "
                + ", ".join(sorted(routing))
                + "."
            )
        return False
    for refused in ("percentiles", "output_dir"):
        if refused in routing:
            raise TypeError(
                f"{function}() does not take '{refused}'"
                + (" (use 'percentile')." if refused == "percentiles" else ".")
            )
    if network is None:
        raise ValueError(f"{function}() needs a 'network' or a table of 'travel_times'.")
    assert_network(network)
    return True


def _with_coords(t: _Table, data: Dict[str, Any], keep: Any = slice(None)) -> Dict[str, Any]:
    out: Dict[str, Any] = {"id": _strings(t.ids[keep])}
    if t.coords:
        out["lon"] = t.df["lon"].to_numpy(dtype=np.float64, na_value=np.nan)[keep]
        out["lat"] = t.df["lat"].to_numpy(dtype=np.float64, na_value=np.nan)[keep]
    out.update(data)
    return out


def locate_facilities(
    network: Any,
    demand: Any,
    candidates: Any,
    existing: Any = None,
    model: str = "max_cover",
    n_facilities: Any = 1,
    cutoff: Any = None,
    demand_colname: Optional[str] = None,
    mode: Any = "WALK",
    mode_egress: str = "WALK",
    departure_datetime: Optional[Any] = None,
    percentile: Any = 50,
    max_trip_duration: Any = None,
    travel_times: Any = None,
    swap: bool = True,
    min_gain: Any = 0,
    coverage: Any = 1,
    capacity: Any = None,
    unreachable_time: Any = None,
    n_threads: Any = None,
    **routing: Any,
) -> FacilityLocation:
    """Where to open new facilities.

    Chooses, among the candidate sites, where to open facilities so that
    the demand points are served best, by one of four classic location
    models. The travel times from every demand point to every site are
    computed with [`travel_time_matrix()`][peabiru.travel_time_matrix]
    (or taken from ``travel_times``), so any mode, departure time and
    routing option of the matrix applies.

    The models:

    - ``"max_cover"``, maximal covering: with ``n_facilities`` new
      facilities, cover the most demand within ``cutoff`` minutes.
    - ``"set_cover"``, location set covering: the fewest new facilities
      that leave every demand point within ``cutoff`` minutes of one
      (every point some site can cover; the others are reported). With
      ``coverage`` below 1, the fewest that cover that share of the
      demand (partial set covering).
    - ``"p_median"``: ``n_facilities`` new facilities with the smallest
      demand-weighted sum of travel times to the nearest facility.
    - ``"p_center"``: ``n_facilities`` new facilities with the smallest
      travel time for the demand point farthest from its nearest
      facility.

    The ``existing`` facilities are already open and count first: only the
    demand they leave uncovered, or the travel time they leave, drives the
    choice of the new sites.

    The models are solved by heuristics: a greedy construction (each site
    the one that improves the objective most, given the ones before it)
    followed, with ``swap``, by vertex substitution (swap an open new site
    for a closed candidate while that improves the objective). The
    solution is good and reproducible, not proven optimal; for maximal
    covering the greedy solution covers at least 63% (1 - 1/e) of the
    most that could be covered of the demand not yet covered, and
    ``summary["upper_bound"]`` says how good a given solution is: no
    choice of ``n_facilities`` sites covers more demand than that, so the
    solution reaches at least ``covered / upper_bound`` of the optimum.
    Ties go to the candidate listed first, and the result does not depend
    on ``n_threads``. See the guide [Facility location](facility-location.md).

    With ``swap=False`` the sites of ``"max_cover"`` are nested: the first
    ``k`` rows of ``sites`` are the answer for ``n_facilities=k``, so
    asking for as many facilities as there are candidates (with
    ``min_gain`` to stop where a site no longer pays) gives the demand
    covered for every number of facilities in one call;
    [`allocate_budget()`][peabiru.allocate_budget] shares a number of
    facilities among several such curves.

    The models do not depend on the unit of the table: ``travel_times``
    may hold any cost that is not negative, such as a distance in metres;
    ``cutoff``, ``unreachable_time`` and the ``travel_time`` column of the
    result are then in that unit.
    [`distance_matrix()`][peabiru.distance_matrix] makes such a table from
    the straight-line distances between two sets of points.

    Parameters
    ----------
    network : Network or None
        The network of [`build_network()`][peabiru.build_network]; may be
        ``None`` with ``travel_times``.
    demand : pandas.DataFrame or geopandas.GeoDataFrame
        The demand points: ``id``, ``lon``, ``lat`` (or point geometries
        in WGS 84) and, with ``demand_colname``, their weights.
    candidates : pandas.DataFrame or geopandas.GeoDataFrame
        The sites where a facility could open: ``id``, ``lon``, ``lat``.
    existing : pandas.DataFrame or geopandas.GeoDataFrame, optional
        The facilities already open: ``id``, ``lon``, ``lat``. Their ids
        may not repeat those of the candidates.
    model : str, default "max_cover"
        ``"max_cover"``, ``"set_cover"``, ``"p_median"`` or ``"p_center"``.
    n_facilities : int, default 1
        How many new facilities to open. Fewer come back when no further
        site improves the objective. Ignored by ``"set_cover"``.
    cutoff : number
        The service standard of the covering models, in minutes: a point
        is covered by a site at most this far (``travel time <= cutoff``).
        Required by ``"max_cover"`` and ``"set_cover"``.
    demand_colname : str, optional
        The column of ``demand`` with the weight of each point (residents,
        pupils...): finite and not negative. Without it every point
        weighs 1. In ``"set_cover"`` and ``"p_center"`` a point with
        weight 0 is not demand, and the others count the same.
    mode, mode_egress, departure_datetime
        How the demand points travel to the sites, as in
        [`travel_time_matrix()`][peabiru.travel_time_matrix] (default: on
        foot).
    percentile : int, default 50
        The travel-time percentile used (public transport over a time
        window).
    max_trip_duration : int, optional
        The longest trip considered, in minutes. Default: ``cutoff``
        (rounded up) for the covering models, 120 for the others. A demand
        point farther than this from every facility counts as reaching
        none.
    travel_times : pandas.DataFrame, optional
        A table of travel times to use instead of routing: ``from_id``
        (demand point), ``to_id`` (site) and ``travel_time_pXX`` for the
        ``percentile`` (or ``travel_time``), in minutes, as
        [`travel_time_matrix()`][peabiru.travel_time_matrix] returns it,
        or ``distance``, as [`distance_matrix()`][peabiru.distance_matrix]
        does. A pair that is absent or has a missing time is unreachable;
        rows of other points are ignored. With it, ``network`` and the
        routing arguments are not used and the points need only their
        ``id``.
    swap : bool, default True
        Improve the greedy solution by vertex substitution (for
        ``"set_cover"``, drop the sites the others make redundant).
    min_gain : number, default 0
        ``"max_cover"`` stops opening sites when the best one left would
        cover less than this much demand.
    coverage : number, default 1
        For ``"set_cover"``, the share of the total demand to cover, what
        the existing facilities cover included: above 0 and at most 1.
        With 1 every demand point that some site can cover is covered.
        Below 1 the answer is the fewest sites found that cover that share
        of the demand, chosen by the demand each newly covers (the weights
        count); when the target is out of reach, all the demand that can
        be covered is.
    capacity : number or str, optional
        For ``"max_cover"``, how much demand one facility can serve: a
        positive number, or the name of a numeric column of ``candidates``
        (and of ``existing``, when given) with the capacity at each site.
        Without it a facility serves all the demand within the cutoff.
        With it the model is the capacitated maximal covering: a candidate
        may open more than once (``sites`` has one row per facility opened
        and repeats the site), ``n_facilities`` counts facilities and may
        exceed the number of candidates, and ``swap`` has no effect.
        Facilities open one at a time, each where it would serve the most
        demand not yet served, the nearest demand points first; a point
        may be served in part, or by more than one facility. The existing
        facilities serve first, each pair of facility and demand point in
        the order of their travel times. ``summary["covered"]`` is then
        the demand served, ``candidates`` gains ``units`` and ``demand``
        gains ``served`` (the share of the point's demand served, 0 to 1);
        ``covered`` keeps its meaning (within the cutoff of a facility,
        whether or not it has room). The result's ``flows`` then says who
        serves whom.
    unreachable_time : number, optional
        For ``"p_median"`` and ``"p_center"``, the minutes charged to a
        demand point that reaches no open facility. Default: twice the
        longest travel time of the table.
    n_threads : int, optional
        Threads (default: all cores).
    **routing
        Any other argument of
        [`travel_time_matrix()`][peabiru.travel_time_matrix]:
        ``time_window``, ``walk_speed``, ``max_walk_time``, ``seed`` and
        so on (not ``percentiles`` or ``output_dir``).

    Returns
    -------
    FacilityLocation
        Four tables: ``sites``, ``candidates``, ``demand`` and
        ``summary`` (see [`FacilityLocation`][peabiru.FacilityLocation]).

    Examples
    --------
    Two new schools among the 27 sample points, so that the most
    residents are within a 12-minute walk of a school:

    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path())
    >>> points = peabiru.sample_points()
    >>> schools = points[points["schools"] > 0]
    >>> others = points[points["schools"] == 0]
    >>> found = peabiru.locate_facilities(
    ...     network, points, others, existing=schools,
    ...     model="max_cover", n_facilities=2, cutoff=12,
    ...     demand_colname="population", mode="WALK",
    ... )
    >>> list(found.sites.columns)
    ['id', 'lon', 'lat', 'order', 'marginal', 'cumulative']
    >>> list(found.sites["id"])
    ['89a8100c03bffff', '89a8100c383ffff']
    >>> found.summary["covered_before"], found.summary["covered"]
    (37876.0, 46217.0)
    """
    function = "locate_facilities"
    routed = _check_source(network, travel_times, routing, function)
    assert_string(model, "model")
    model = str(scalar(model))
    if model not in MODELS:
        raise ValueError(
            "Assertion on 'model' failed: Must be element of set "
            "{'max_cover','set_cover','p_median','p_center'}, but is " + repr(model) + "."
        )
    covering = model in ("max_cover", "set_cover")
    n_facilities = assert_count(n_facilities, "n_facilities", positive=model != "set_cover")
    if covering:
        if cutoff is None:
            raise ValueError(
                f"Assertion on 'cutoff' failed: Must not be None when model is {model} "
                "(the minutes within which a demand point is covered)."
            )
        assert_number(cutoff, "cutoff", lower=0, finite=True)
        cutoff = float(scalar(cutoff))
    elif cutoff is not None:
        raise ValueError(
            f"Assertion on 'cutoff' failed: Must be None when model is {model} "
            "(the model has no service standard)."
        )
    assert_flag(swap, "swap")
    assert_number(min_gain, "min_gain", lower=0, finite=True)
    assert_number(coverage, "coverage", lower=0, upper=1)
    if float(scalar(coverage)) <= 0:
        raise ValueError("Assertion on 'coverage' failed: Must be greater than 0.")
    assert_number(unreachable_time, "unreachable_time", lower=0, finite=True, none_ok=True)
    percentile = _percentile(percentile)
    if max_trip_duration is not None:
        max_trip_duration = assert_count(max_trip_duration, "max_trip_duration", positive=True)
    threads = assign_n_threads(n_threads)

    d = _points(demand, "demand", routed)
    c = _points(candidates, "candidates", routed)
    e = None if existing is None else _points(existing, "existing", routed)
    w = _weights(d, demand_colname, "demand", "demand_colname")
    n_existing = 0 if e is None else len(e.ids)
    if e is not None:
        shared = sorted(set(e.ids.tolist()) & set(c.ids.tolist()))
        if shared:
            raise ValueError(
                "`candidates` and `existing` must not share ids.\n✖ Shared id"
                + ("" if len(shared) == 1 else "s")
                + ": "
                + ", ".join(repr(s) for s in shared[:10])
                + "."
            )
    if len(c.ids) == 0:
        raise ValueError("`candidates` must have at least one site.")

    # the sites of the table: the existing facilities, then the candidates
    if e is None:
        sites = c
    else:
        frame = pd.DataFrame({"id": np.concatenate([e.ids, c.ids])})
        if routed:
            frame["lon"] = np.concatenate([e.df["lon"].to_numpy(), c.df["lon"].to_numpy()])
            frame["lat"] = np.concatenate([e.df["lat"].to_numpy(), c.df["lat"].to_numpy()])
        sites = _Table(frame["id"].to_numpy(dtype=object), frame, routed)
    if max_trip_duration is None:
        max_trip_duration = max(1, math.ceil(cutoff)) if covering else 120
    if routed:
        routing = dict(
            routing, mode=mode, mode_egress=mode_egress,
            departure_datetime=departure_datetime, n_threads=n_threads,
        )
    pi, pj, pt = _pairs(
        network, d, sites, travel_times, percentile, max_trip_duration, routing, function
    )
    room = _capacity(capacity, e, c, model)
    with core_errors(function):
        r = _peabiru.locate_facilities(
            len(d.ids), len(sites.ids), pi, pj, pt, np.ascontiguousarray(w).tobytes(),
            list(range(n_existing)), model, n_facilities,
            cutoff if covering else math.nan, bool(swap), float(scalar(min_gain)),
            float(scalar(coverage)), np.ascontiguousarray(room).tobytes(),
            None if unreachable_time is None else float(scalar(unreachable_time)), threads,
        )

    chosen = _i32(r["sites"]) - n_existing
    site_table = pd.DataFrame(
        _with_coords(
            c,
            {
                "order": np.arange(1, len(chosen) + 1, dtype=np.int32),
                "marginal": _f64(r["marginal"]),
                "cumulative": _f64(r["cumulative"]),
            },
            chosen,
        )
    )
    is_chosen = np.zeros(len(c.ids), dtype=bool)
    is_chosen[chosen] = True
    candidate_columns = {"potential": _f64(r["potential"])[n_existing:], "chosen": is_chosen}
    if len(room):
        candidate_columns["units"] = np.bincount(chosen, minlength=len(c.ids)).astype(np.int32)
    candidate_table = pd.DataFrame(_with_coords(c, candidate_columns))
    assigned = _i32(r["assigned_site"])
    minutes = _f64(r["assigned_minutes"])
    none = assigned == _NA
    facility = np.empty(len(d.ids), dtype=object)
    facility[~none] = sites.ids[assigned[~none]]
    facility[none] = None
    covered = (minutes <= cutoff) if covering else ~none
    demand_columns = {
        "demand": w,
        "facility_id": _strings(facility),
        "travel_time": minutes,
        "covered": covered,
    }
    if len(room):
        demand_columns["served"] = np.divide(
            _f64(r["served"]), w, out=np.zeros(len(w)), where=w > 0
        )
    demand_table = pd.DataFrame(_with_coords(d, demand_columns))
    summary = {
        "model": model,
        "n_sites": int(len(chosen)),
        "objective_before": r["objective_before"],
        "objective_greedy": r["objective_greedy"],
        "objective": r["objective"],
        "covered_before": r["covered_before"] if covering else None,
        "covered": r["covered"] if covering else None,
        "upper_bound": r["upper_bound"] if model == "max_cover" else None,
        "total_demand": r["total_demand"],
        "unservable_demand": r["unservable_demand"],
        "n_swaps": r["n_swaps"],
    }
    flows = None
    if len(room):
        flows = pd.DataFrame(
            {
                "demand_id": _strings(d.ids[_i32(r["flow_demand"])]),
                "facility_id": _strings(sites.ids[_i32(r["flow_site"])]),
                "served": _f64(r["flow_served"]),
            }
        )
    return FacilityLocation(site_table, candidate_table, demand_table, summary, flows)


def floating_catchment(
    network: Any,
    demand: Any,
    supply: Any,
    cutoff: Any = None,
    decay_function: str = "step",
    decay_value: Optional[float] = None,
    demand_colname: Optional[str] = None,
    supply_colname: Optional[str] = None,
    mode: Any = "WALK",
    mode_egress: str = "WALK",
    departure_datetime: Optional[Any] = None,
    percentile: Any = 50,
    max_trip_duration: Any = None,
    travel_times: Any = None,
    **routing: Any,
) -> FloatingCatchment:
    """Supply against demand around each place: the two-step floating
    catchment area.

    Step 1: the supply of each facility (places, staff, beds) is divided
    by the demand within its catchment. Step 2: each demand point adds up
    the ratios of the facilities within its catchment. The result, per
    demand point, is supply per unit of demand, which accounts both for
    how near the facilities are and for how many others compete for them.

    With ``decay_function="step"`` a pair of demand point and facility
    counts in full up to ``cutoff`` minutes and not at all beyond: the
    two-step floating catchment area in its original form. Any other decay
    function gives the enhanced form, in which nearer pairs weigh more, in
    both steps; the functions and their values are those of
    [`accessibility()`][peabiru.accessibility].

    The sum over the demand points of demand times ``accessibility``
    equals the supply of the facilities that have any demand in their
    catchment.

    Parameters
    ----------
    network : Network or None
        The network of [`build_network()`][peabiru.build_network]; may be
        ``None`` with ``travel_times``.
    demand : pandas.DataFrame or geopandas.GeoDataFrame
        The demand points: ``id``, ``lon``, ``lat`` and, with
        ``demand_colname``, their weights.
    supply : pandas.DataFrame or geopandas.GeoDataFrame
        The facilities: ``id``, ``lon``, ``lat`` and, with
        ``supply_colname``, their capacities.
    cutoff : number
        The catchment in minutes (``travel time <= cutoff`` for
        ``"step"``; the half-life, centre or median of the other
        functions). ``None`` with ``"fixed_exponential"``.
    decay_function : str, default "step"
        ``"step"``, ``"exponential"``, ``"fixed_exponential"``,
        ``"linear"`` or ``"logistic"``.
    decay_value : number, optional
        The parameter of ``"fixed_exponential"``, ``"linear"`` and
        ``"logistic"``, as in [`accessibility()`][peabiru.accessibility].
    demand_colname, supply_colname : str, optional
        The columns with the weight of each demand point and the capacity
        of each facility; without them each counts 1.
    mode, mode_egress, departure_datetime
        How the demand points travel to the facilities, as in
        [`travel_time_matrix()`][peabiru.travel_time_matrix] (default: on
        foot).
    percentile : int, default 50
        The travel-time percentile used.
    max_trip_duration : int, optional
        The longest trip considered, in minutes. Default: ``cutoff``
        (rounded up) for ``"step"``, 120 for the other functions, which
        still weight the trips beyond the cutoff.
    travel_times : pandas.DataFrame, optional
        A table of travel times to use instead of routing (see
        [`locate_facilities()`][peabiru.locate_facilities]).
    **routing
        Any other argument of
        [`travel_time_matrix()`][peabiru.travel_time_matrix].

    Returns
    -------
    FloatingCatchment
        Two tables: ``demand`` and ``supply`` (see
        [`FloatingCatchment`][peabiru.FloatingCatchment]).

    Examples
    --------
    Schools per resident within a 20-minute walk, for the 27 sample
    points:

    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path())
    >>> points = peabiru.sample_points()
    >>> schools = points[points["schools"] > 0]
    >>> fca = peabiru.floating_catchment(
    ...     network, points, schools, cutoff=20,
    ...     demand_colname="population", supply_colname="schools", mode="WALK",
    ... )
    >>> list(fca.demand.columns)
    ['id', 'lon', 'lat', 'demand', 'accessibility']
    >>> list(fca.supply.columns)
    ['id', 'lon', 'lat', 'supply', 'catchment_demand', 'ratio']
    """
    function = "floating_catchment"
    routed = _check_source(network, travel_times, routing, function)
    fun, value = assign_decay_function(decay_function, decay_value)
    if fun == "fixed_exponential":
        if cutoff is not None:
            raise ValueError(
                "Assertion on cutoff failed: must be None when decay_function "
                "is fixed_exponential."
            )
        cut = math.nan
    else:
        if cutoff is None:
            raise ValueError(
                "Assertion on cutoff failed: must not be None when decay_function "
                f"is {fun}."
            )
        assert_number(cutoff, "cutoff", lower=0, finite=True)
        cut = float(scalar(cutoff))
        if cut <= 0:
            raise ValueError("Assertion on 'cutoff' failed: Must be greater than 0.")
    percentile = _percentile(percentile)
    if max_trip_duration is not None:
        max_trip_duration = assert_count(max_trip_duration, "max_trip_duration", positive=True)
    d = _points(demand, "demand", routed)
    s = _points(supply, "supply", routed)
    w = _weights(d, demand_colname, "demand", "demand_colname")
    cap = _weights(s, supply_colname, "supply", "supply_colname")
    if max_trip_duration is None:
        max_trip_duration = max(1, math.ceil(cut)) if fun == "step" else 120
    if routed:
        routing = dict(
            routing, mode=mode, mode_egress=mode_egress,
            departure_datetime=departure_datetime,
        )
    pi, pj, pt = _pairs(
        network, d, s, travel_times, percentile, max_trip_duration, routing, function
    )
    with core_errors(function):
        r = _peabiru.floating_catchment(
            len(d.ids), len(s.ids), pi, pj, pt,
            np.ascontiguousarray(w).tobytes(), np.ascontiguousarray(cap).tobytes(),
            cut, fun, value,
        )
    demand_table = pd.DataFrame(
        _with_coords(d, {"demand": w, "accessibility": _f64(r["index"])})
    )
    supply_table = pd.DataFrame(
        _with_coords(
            s,
            {
                "supply": cap,
                "catchment_demand": _f64(r["catchment_demand"]),
                "ratio": _f64(r["ratio"]),
            },
        )
    )
    return FloatingCatchment(demand_table, supply_table)


def distance_matrix(origins: Any, destinations: Any, max_distance: Any) -> pd.DataFrame:
    """Straight-line distances between two sets of points.

    Every pair of an origin and a destination at most ``max_distance``
    metres apart in a straight line, with the distance. It needs no
    network, and its result is a table that
    [`locate_facilities()`][peabiru.locate_facilities] and
    [`floating_catchment()`][peabiru.floating_catchment] take in
    ``travel_times``, for the cases in which the service standard is a
    distance (a water point within 1 km) or the streets of the area are
    not mapped well enough to route on.

    The distance is the great-circle one on a sphere of radius
    6,367,450 m, the same that measures the streets of a network, and is
    the same on every platform. A pair at distance 0 is a pair. Only the
    pairs within ``max_distance`` are computed, so two large sets of
    points with a short distance take little time and memory.

    Parameters
    ----------
    origins, destinations : pandas.DataFrame or geopandas.GeoDataFrame
        The points: ``id``, ``lon``, ``lat`` (or point geometries in
        WGS 84).
    max_distance : number
        The longest distance kept, in metres (``distance <= max_distance``).

    Returns
    -------
    pandas.DataFrame
        One row per pair, ordered as the origins and, within each, as the
        destinations: ``from_id``, ``to_id`` and ``distance`` (metres).

    Examples
    --------
    >>> import peabiru
    >>> points = peabiru.sample_points()
    >>> near = peabiru.distance_matrix(points, points, max_distance=800)
    >>> found = peabiru.locate_facilities(
    ...     None, points, points, model="max_cover", n_facilities=2, cutoff=800,
    ...     demand_colname="population", travel_times=near,
    ... )
    """
    assert_number(max_distance, "max_distance", lower=0, finite=True)
    a = _points(origins, "origins", True)
    b = _points(destinations, "destinations", True)

    def coords(t: _Table, name: str) -> bytes:
        return np.ascontiguousarray(
            t.df[name].to_numpy(dtype=np.float64, na_value=np.nan)
        ).tobytes()

    with core_errors("distance_matrix"):
        r = _peabiru.distance_pairs(
            coords(a, "lon"), coords(a, "lat"), coords(b, "lon"), coords(b, "lat"),
            float(scalar(max_distance)),
        )
    return pd.DataFrame(
        {
            "from_id": _strings(a.ids[_i32(r["from"])]),
            "to_id": _strings(b.ids[_i32(r["to"])]),
            "distance": _f64(r["metres"]),
        }
    )


def allocate_budget(
    curves: Any,
    budget: Any,
    groups: Any = None,
    criterion: str = "utilitarian",
    weights: Optional[str] = None,
    tiers: Optional[str] = None,
    eligible: Optional[str] = None,
) -> BudgetAllocation:
    """Share a budget of facilities among groups.

    Given, for each group (a municipality, a district), what its first,
    second, third... new facility would add, decides how many facilities
    each group gets out of a common budget, and in what order.

    The curves come from
    [`locate_facilities()`][peabiru.locate_facilities] with
    ``model="max_cover"`` and ``swap=False``, one call per group asking
    for as many facilities as there are candidates: the ``marginal``
    column of ``sites`` is then what each further facility adds, and it
    does not increase.

    With ``criterion="utilitarian"`` each facility goes to the group where
    the next one adds most. Because the gains of a group do not increase,
    this covers the most demand possible, for the budget asked and for
    every smaller one (marginal analysis; Fox, 1966). With ``"maximin"``
    each facility goes to the group with the lowest share of its demand
    covered that still has a facility to open, which gives the highest
    possible lowest share, again for every budget. Ties go to the larger
    gain, then to the group listed first. The difference between the
    ``covered`` of the two criteria for the same budget is what the fairer
    allocation costs (Bertsimas, Farias and Trichakis, 2011).

    Three columns of ``groups``, named in ``weights``, ``tiers`` and
    ``eligible``, change who comes first:

    - ``weights``: how much the demand of each group counts (say 2 where
      the need is most urgent, 1 elsewhere). ``"utilitarian"`` multiplies
      the gains of a group by its weight; as the weighted gains still do
      not increase, this is the largest weighted sum for every budget.
      ``"maximin"`` divides the share covered of a group by its weight,
      so that a group of weight 2 at 60% is served before one of weight 1
      at 40%.
    - ``tiers``: whole numbers, the lowest first. A facility only goes to
      a group when no group of a lower tier has one left to open that
      adds anything; within the tier the criterion decides. With
      ``"maximin"`` this is "the worst covered among the most urgent
      first".
    - ``eligible``: ``False`` for the groups that get no facility. They
      stay in the result with zero units and count in ``covered`` and in
      ``lowest_share``.

    The result is never weighted: ``marginal``, ``covered``, ``gained``
    and the shares are demand as given, so that runs with and without the
    columns can be compared.

    Parameters
    ----------
    curves : pandas.DataFrame
        One row per facility of each group: ``group`` and ``marginal``
        (what that facility adds, not negative), the rows of a group in
        the order of its facilities (or ordered by the column ``order``,
        when there is one).
    budget : int
        How many facilities to share out. Fewer are given when the groups
        have no more facilities that add anything.
    groups : pandas.DataFrame, optional
        One row per group: ``group``, ``total`` (its demand) and,
        optionally, ``covered`` (the demand covered before any new
        facility; 0 without the column). Required by ``"maximin"``;
        without it the shares are NaN. A group may have no row in
        ``curves``.
    criterion : str, default "utilitarian"
        ``"utilitarian"`` or ``"maximin"``.
    weights : str, optional
        The name of a column of ``groups`` with the weight of each group,
        above zero. Without it every group weighs 1.
    tiers : str, optional
        The name of a column of ``groups`` with the priority tier of each
        group, a whole number from 0, the lowest served first. Without it
        there is one tier.
    eligible : str, optional
        The name of a boolean column of ``groups``: whether each group
        may receive facilities. Without it all may.

    Returns
    -------
    BudgetAllocation
        ``steps`` and ``groups``, two tables.

    Examples
    --------
    >>> import pandas as pd
    >>> import peabiru
    >>> curves = pd.DataFrame({
    ...     "group": ["north", "north", "north", "south", "south"],
    ...     "marginal": [500, 200, 50, 400, 300],
    ... })
    >>> groups = pd.DataFrame(
    ...     {"group": ["north", "south"], "covered": [1000, 0], "total": [2000, 1000]}
    ... )
    >>> list(peabiru.allocate_budget(curves, 3, groups).steps["group"])
    ['north', 'south', 'south']
    >>> list(peabiru.allocate_budget(curves, 3, groups, criterion="maximin").steps["group"])
    ['south', 'south', 'north']

    The south counts double; then the north first, whatever it adds:

    >>> groups = groups.assign(weight=[1, 2], tier=[0, 1])
    >>> list(peabiru.allocate_budget(curves, 3, groups, weights="weight").steps["group"])
    ['south', 'south', 'north']
    >>> list(peabiru.allocate_budget(curves, 3, groups, tiers="tier").steps["group"])
    ['north', 'north', 'north']
    """
    budget = assert_count(budget, "budget", positive=True)
    assert_string(criterion, "criterion")
    if criterion not in ("utilitarian", "maximin"):
        raise ValueError(
            "Assertion on 'criterion' failed: Must be element of set "
            f"{{'utilitarian','maximin'}}, but is '{criterion}'."
        )
    if not isinstance(curves, pd.DataFrame):
        raise TypeError("'curves' must be a 'DataFrame'.")
    missing = [c for c in ("group", "marginal") if c not in curves.columns]
    if missing:
        raise ValueError(
            "Assertion on 'curves' failed: Names must include the elements "
            "{'group','marginal'}, but is missing elements {"
            + ",".join(f"'{c}'" for c in missing) + "}."
        )
    if curves["group"].isna().any():
        raise ValueError("'curves' must not have missing values in 'group'.")
    own = curves["group"].astype(str).to_numpy(dtype=object)
    gains = pd.to_numeric(curves["marginal"], errors="coerce").to_numpy(dtype=np.float64)
    rank = (
        pd.to_numeric(curves["order"]).to_numpy(dtype=np.float64)
        if "order" in curves.columns
        else np.arange(len(own), dtype=np.float64)
    )
    if groups is None:
        if criterion == "maximin":
            raise ValueError(
                "Assertion on 'groups' failed: Must not be None when criterion is maximin "
                "(the demand of each group, for its share covered)."
            )
        ids = pd.unique(own)
        covered = np.zeros(len(ids))
        total = np.full(len(ids), np.nan)
    else:
        if not isinstance(groups, pd.DataFrame):
            raise TypeError("'groups' must be a 'DataFrame'.")
        missing = [c for c in ("group", "total") if c not in groups.columns]
        if missing:
            raise ValueError(
                "Assertion on 'groups' failed: Names must include the elements "
                "{'group','total'}, but is missing elements {"
                + ",".join(f"'{c}'" for c in missing) + "}."
            )
        ids = groups["group"].astype(str).to_numpy(dtype=object)
        if pd.Series(ids).duplicated().any():
            raise ValueError("`groups` must not contain duplicated groups.")
        absent = [g for g in pd.unique(own) if g not in set(ids)]
        if absent:
            raise ValueError(
                "'curves' has groups that 'groups' does not: "
                + ", ".join(f'"{g}"' for g in absent[:10]) + "."
            )
        total = pd.to_numeric(groups["total"]).to_numpy(dtype=np.float64)
        covered = (
            pd.to_numeric(groups["covered"]).to_numpy(dtype=np.float64)
            if "covered" in groups.columns
            else np.zeros(len(ids))
        )
        if np.isnan(total).any() or np.isnan(covered).any():
            raise ValueError("'groups' must not have missing values in 'total' or 'covered'.")

    def rule(column: Any, name: str) -> Any:
        if column is None:
            return None
        assert_string(column, name)
        if groups is None:
            raise ValueError(
                f"Assertion on '{name}' failed: Must be None without 'groups' "
                "(it names a column of 'groups')."
            )
        if column not in groups.columns:
            raise ValueError(
                f"Assertion on '{name}' failed: 'groups' has no column \"{column}\"."
            )
        return groups[column]

    weight, tier, open_ = rule(weights, "weights"), rule(tiers, "tiers"), rule(eligible, "eligible")
    if weight is None:
        weight = np.ones(len(ids))
    else:
        weight = pd.to_numeric(weight, errors="coerce").to_numpy(dtype=np.float64, na_value=np.nan)
        if not (np.isfinite(weight) & (weight > 0)).all():
            raise ValueError(
                f"Assertion on 'groups[\"{weights}\"]' failed: Must be finite and greater than 0."
            )
    if tier is None:
        tier = np.zeros(len(ids))
    else:
        tier = pd.to_numeric(tier, errors="coerce").to_numpy(dtype=np.float64, na_value=np.nan)
        if not (np.isfinite(tier) & (tier >= 0) & (tier == np.round(tier)) & (tier < 2**31)).all():
            raise ValueError(
                f"Assertion on 'groups[\"{tiers}\"]' failed: Must be whole numbers from 0."
            )
    if open_ is None:
        open_ = np.ones(len(ids), dtype=bool)
    else:
        if not pd.api.types.is_bool_dtype(open_) or open_.isna().any():
            raise ValueError(
                f"Assertion on 'groups[\"{eligible}\"]' failed: Must be boolean, "
                "with no missing values."
            )
        open_ = open_.to_numpy(dtype=bool)
    index = {g: k for k, g in enumerate(ids)}
    at = np.array([index[g] for g in own], dtype=np.int64)
    by_group = np.lexsort((rank, at))
    lengths = np.bincount(at, minlength=len(ids)).tolist()
    ordered, group_of = gains[by_group], at[by_group]
    up = np.flatnonzero(
        (np.diff(group_of) == 0) & (np.diff(ordered) > 1e-9 * np.abs(ordered[:-1]))
    )
    if len(up):
        k = int(up[0])
        raise ValueError(
            f'The gains of a group may not increase: in group "{ids[group_of[k]]}" a facility '
            f"adds {ordered[k + 1]:g} after one that adds {ordered[k]:g} (the curves of "
            "max_cover solved with swap=False do not increase)."
        )
    with core_errors("allocate_budget"):
        r = _peabiru.allocate_budget(
            np.ascontiguousarray(gains[by_group]).tobytes(), lengths,
            covered.tolist(), total.tolist(), budget, criterion,
            weight.tolist(), tier.astype(np.int64).tolist(), open_.tolist(),
        )
    given = _i32(r["group"])
    gain = _f64(r["gain"])
    gained = np.bincount(given, weights=gain, minlength=len(ids))
    known = groups is not None
    priority = _i32(r["priority"])
    steps = pd.DataFrame(
        {
            "order": np.arange(1, len(given) + 1, dtype=np.int32),
            "group": _strings(ids[given]),
            "marginal": gain,
            "covered": _f64(r["covered"]),
            "lowest_share": _f64(r["lowest_share"]),
        }
    )
    with np.errstate(invalid="ignore", divide="ignore"):
        share = np.where(total > 0, (covered + gained) / total, 1.0) if known else np.full(len(ids), np.nan)
    table = pd.DataFrame(
        {
            "group": _strings(ids),
            "units": _i32(r["units"]),
            "gained": gained,
            "covered": covered + gained,
            "share": share,
            "priority": pd.array(np.where(priority < 0, 0, priority + 1), dtype="Int32"),
        }
    )
    table.loc[priority < 0, "priority"] = pd.NA
    return BudgetAllocation(steps, table)
