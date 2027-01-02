"""Building a transport network: ``build_network()``."""

from __future__ import annotations

import math
import os
import re
import sys
import time
import warnings
from typing import Any, Dict, List, Mapping, Optional, Tuple, Union

import numpy as np

from . import _peabiru
from ._assign import assign_n_threads
from ._checks import assert_flag, assert_string, fail_assert, is_number, scalar

PathLike = Union[str, "os.PathLike[str]"]


class Network:
    """A transport network built by [`build_network()`][peabiru.build_network].

    It holds the street network and, when the data directory had GTFS
    feeds, the public transport layer, in memory. Pass it to the routing
    functions. To keep it, write it to a file with
    [`save_network()`][peabiru.save_network] and read it with
    [`load_network()`][peabiru.load_network], which takes a fraction of the
    time of building it. It can be pickled, and so be sent to the workers
    of a ``multiprocessing`` pool: the pickle holds the bytes of the saved
    network (tens of megabytes for a city), and each process that reads it
    gets its own copy.

    Attributes
    ----------
    data_path : str or None
        The directory the network was built from (also in a network read
        from a file, where it may no longer exist); ``None`` in a network
        whose file does not say.
    elevation : str
        The slope cost function in use: ``"TOBLER"``, ``"MINETTI"`` or
        ``"NONE"`` (also when the directory has no ``.tif`` raster).
    has_tif : bool
        Whether the directory has a ``.tif`` raster. Walking matrices with
        more origins than destinations are routed from the destinations
        (and the columns swapped back), except when it has one.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> network.elevation, network.has_tif
    ('NONE', False)
    """

    def __init__(
        self, core: Any, data_path: Optional[str], elevation: str, has_tif: bool
    ) -> None:
        self._core = core
        self.data_path = data_path
        self.elevation = elevation
        self.has_tif = has_tif

    def info(self) -> Dict[str, Any]:
        """Sizes of the network.

        Returns
        -------
        dict
            ``vertices`` and ``edges`` of the street network and its
            ``elevation`` model (``"TOBLER"``, ``"MINETTI"`` or ``"NONE"``);
            ``street_names`` (whether it keeps the names of the streets, for
            [`street_edges()`][peabiru.street_edges],
            [`driving_directions()`][peabiru.driving_directions] and the
            directions of [`match_trace()`][peabiru.match_trace]);
            ``car_hierarchy`` (whether its car trips were prepared when it
            was built, with the ``car_hierarchy`` of
            [`build_network()`][peabiru.build_network]); ``car_only``
            (whether it was built for cars alone); ``road_features`` (whether
            it knows its tolls, ferries and unpaved streets, with the
            ``road_features`` of ``build_network()``); ``feeds`` (the
            GTFS feed ids), ``stops``, ``patterns``, ``services`` and
            ``frequencies`` (whether any trip is frequency-based) of the
            public transport layer.

        Examples
        --------
        >>> import peabiru
        >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
        >>> info = network.info()
        >>> info["feeds"], info["frequencies"]
        (['spo_gtfs'], True)
        """
        return dict(self._core.info())

    def __repr__(self) -> str:
        i = self.info()
        kept = [
            what
            for key, what in (
                ("street_names", "street names"),
                ("car_hierarchy", "the car hierarchy"),
                ("road_features", "road features"),
            )
            if i[key]
        ]
        kept = [", ".join(kept[:-1]), *kept[-1:]] if len(kept) > 1 else kept
        lines = [
            "<peabiru.Network>",
            f"  data path: {self.data_path}",
            f"  streets:   {i['vertices']:,} vertices, {i['edges']:,} edges"
            + (", for cars alone" if i["car_only"] else "")
            + (f", with {' and '.join(kept)}" if kept else ""),
        ]
        if i["car_only"]:
            lines.append("  transit:   none (built for cars alone)")
        elif not i["feeds"]:
            lines.append("  transit:   none (no GTFS feed)")
        else:
            freq = ", frequency-based trips" if i["frequencies"] else ""
            lines.append(
                f"  transit:   {len(i['feeds'])} feed(s) ({', '.join(i['feeds'])}), "
                f"{i['stops']:,} stops, {i['patterns']:,} patterns, "
                f"{i['services']:,} services{freq}"
            )
        lines.append(f"  elevation: {self.elevation}")
        return "\n".join(lines)

    def __reduce__(self) -> Any:
        # the bytes of the saved network, which hold all of it
        return (_from_bytes, (self._core.to_bytes(),))


def _from_core(core: Any) -> Network:
    """The Network of a core network read from a file or from bytes."""
    # what build_network() knew about the directory, kept with the network;
    # a file written without them (by the engine alone) has no directory,
    # and a raster if it has slope costs
    elevation = core.info()["elevation"]
    has_tif = core.note("has_tif")
    return Network(
        core,
        core.note("data_path"),
        elevation,
        elevation != "NONE" if has_tif is None else has_tif == "true",
    )


def _from_bytes(data: bytes) -> Network:
    """A Network from its pickle: no warnings, the build gave them."""
    return _from_core(_peabiru.network_from_bytes(data))


def save_network(network: Network, path: PathLike, mappable: bool = False) -> str:
    """Save a network to a file.

    Writes a network built by [`build_network()`][peabiru.build_network] to
    a file that [`load_network()`][peabiru.load_network] reads back, in
    this or another process, in a fraction of the time it takes to build
    it: the streets, the public transport and the walking tables between
    the stops (most of the work of a build) are read as they were written.
    A network read back gives the same results as the one that was saved,
    in every function.
    [`build_network(cache=True)`][peabiru.build_network] does this for
    you, keeping the network in a file of the data directory and reading it
    from there while the data stay the same.

    The file is in a binary format of peabiru's own, the same in the
    Python, R and JavaScript packages and on every platform, so a network
    saved from one can be read in another. It holds a format version and
    the version of peabiru that wrote it. The format may change from one
    release of peabiru to the next: a file of another version is refused
    with an error that names both, and the network has to be built again
    and saved with the version in use. Keep the ``.pbf`` and GTFS files:
    they remain the source of the network.

    A network built with ``street_names=True`` keeps its names in the
    file, which is then in format 2; one built with
    ``car_hierarchy=True`` keeps the hierarchy, in format 3, with or
    without names, as does one built with ``car_only=True`` or
    ``road_features=True``; any other is in format 1. With ``mappable=True`` any network is in format 4.
    peabiru 0.1.10 and earlier read format 1 only.

    The file is about as large as the network is in memory (tens of
    megabytes for a city with public transport). What the routing
    functions keep in a network to make later calls faster is not saved; a
    network read back makes it again when first needed, as one just built
    does.

    Parameters
    ----------
    network : Network
        A network built by [`build_network()`][peabiru.build_network] (or
        read by [`load_network()`][peabiru.load_network]).
    path : str or os.PathLike
        The file to write. It is created, or replaced if it exists; its
        directory must exist.
    mappable : bool, default False
        Whether to write the file so that
        [`load_network()`][peabiru.load_network] uses it where it is,
        without reading it whole, for networks as large as a country (see
        the Notes).

    Returns
    -------
    str
        ``path``, as a string.

    Raises
    ------
    OSError
        If the file cannot be written.

    Notes
    -----
    With ``mappable=True`` the file is mapped into memory by
    [`load_network()`][peabiru.load_network], and the streets, their names
    and the car hierarchy are looked at in it as a call needs them, instead
    of being read before. This is for networks as large as a country, and for
    computers with little memory. For Chile with its car hierarchy,
    ``load_network()`` takes 4 milliseconds instead of 0.9 seconds, and the
    first driving directions across the country take 3 MB of memory and some
    105 MB of pages of the file, which the system takes back when it needs
    them, instead of 1.1 GB. The results are the same, in every function.
    The file is 7 to 9% larger for a country. Public transport, if the
    network has any, is still read into memory.

    Of such a file ``load_network()`` checks only the header and the lengths
    of its tables: call [`verify_network()`][peabiru.verify_network] once
    after it was copied or downloaded.

    The file stays in use until the network, and any made from it with
    [`apply_transit_scenario()`][peabiru.apply_transit_scenario], is
    deleted. Do not write to it or cut it short meanwhile: the results
    would be anything, and the process may end. To replace it, write
    another file and rename it over this one, which is what
    ``save_network()`` does, also when ``path`` is the file that
    ``network`` uses. On Windows and on 32-bit systems ``load_network()``
    reads the file whole, and does not hold it.

    Examples
    --------
    >>> import os, tempfile
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> path = os.path.join(tempfile.mkdtemp(), "spo.network")
    >>> _ = peabiru.save_network(network, path)
    >>> peabiru.load_network(path).info()["stops"] == network.info()["stops"]
    True
    """
    assert_network(network)
    if isinstance(path, os.PathLike):
        path = os.fspath(path)
    assert_string(path, "path")
    assert_flag(mappable, "mappable")
    path = os.path.expanduser(path)
    if os.path.isdir(path):
        raise IsADirectoryError(f"'{path}' is a directory: 'path' must name a file")
    network._core.save(path, bool(scalar(mappable)))
    return path


def load_network(path: PathLike) -> Network:
    """Read a network from a file written by ``save_network()``.

    A file that is not a saved network, that is cut short or that was written
    in another version of the format is an error. One saved without
    ``mappable`` is checked whole as it is read, so a damaged one is an error
    too, and never a network that fails later. See
    [`save_network()`][peabiru.save_network] for the file.

    A file saved with ``mappable=True`` is mapped into memory and used
    where it is, instead of being read: this takes milliseconds whatever
    its size. Only its header and the lengths of its tables are checked, so
    a damaged one may be loaded, and a call on it may then give an error or
    a wrong answer: call [`verify_network()`][peabiru.verify_network], which
    checks it whole, once after it was copied or downloaded. Do not change
    the file while the network is in use (see the Notes of
    [`save_network()`][peabiru.save_network]).

    Parameters
    ----------
    path : str or os.PathLike
        The file to read.

    Returns
    -------
    Network
        The network, with the ``data_path``, ``elevation`` and ``has_tif``
        of the one that was saved. The warnings of its build are given
        again.

    Raises
    ------
    FileNotFoundError
        If there is no file at ``path``.
    ValueError
        If the file is not a saved network, is incomplete or damaged (but
        see above for one saved with ``mappable=True``), or is of another
        version of the format.

    Examples
    --------
    >>> import os, tempfile
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> path = os.path.join(tempfile.mkdtemp(), "spo.network")
    >>> _ = peabiru.save_network(network, path)
    >>> peabiru.load_network(path).info()["feeds"]
    ['spo_gtfs']
    """
    core = _peabiru.load_network(_network_file(path))
    network = _from_core(core)
    for message in core.build_warnings():
        warnings.warn(message, stacklevel=2)
    return network


def verify_network(path: PathLike) -> None:
    """Check the whole file of a saved network.

    A file saved with ``mappable=True`` is used from where it is by
    [`load_network()`][peabiru.load_network], which does not read all of
    it, and so does not see all that may be wrong with it. This function
    does: that its bytes are those that were written, that every number in it
    that stands for a street, a name or a place in a table is one that is
    there, and that what was worked out from the streets and saved with
    them is what they give. Call it once after a file was copied or downloaded.
    It takes seconds for a country (6.5 for Argentina).

    It takes a file of any format; those saved without ``mappable`` are
    checked by [`load_network()`][peabiru.load_network] too, each time.

    This finds damage. It cannot tell a file made up on purpose, whose
    numbers agree with each other and with its checksum, and the results of
    such a file may be wrong (car trips slower than the fastest, for one). If
    you distribute network files, publish a cryptographic hash of them (such
    as SHA-256) or sign them, and check that on the files you receive.

    Parameters
    ----------
    path : str or os.PathLike
        The file to check, which [`save_network()`][peabiru.save_network]
        wrote.

    Returns
    -------
    None
        When nothing is wrong with the file.

    Raises
    ------
    FileNotFoundError
        If there is no file at ``path``.
    ValueError
        If anything is wrong with the file; the message says what.

    Examples
    --------
    >>> import os, tempfile
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> path = os.path.join(tempfile.mkdtemp(), "spo.network")
    >>> _ = peabiru.save_network(network, path, mappable=True)
    >>> peabiru.verify_network(path)
    >>> peabiru.load_network(path).info() == network.info()
    True
    """
    _peabiru.verify_network(_network_file(path))


def _network_file(path: PathLike) -> str:
    """The file of a saved network, which must be there."""
    if isinstance(path, os.PathLike):
        path = os.fspath(path)
    assert_string(path, "path")
    path = os.path.expanduser(path)
    if not os.path.isfile(path):
        raise FileNotFoundError(f"File '{path}' does not exist")
    return path


def assert_network(x: Any) -> None:
    if not isinstance(x, Network):
        raise TypeError(
            "Assertion on 'network' failed: Must be a 'peabiru.Network' "
            "(see build_network())."
        )


_SURFACE_FACTORS = ("paved", "rough_paved", "cobble", "compacted", "gravel", "earth", "soft")
_SMOOTHNESS_SPEEDS = ("intermediate", "bad", "very_bad", "horrible", "very_horrible", "impassable")


def _surface_speeds(x: Any) -> Optional[List[Tuple[str, float]]]:
    """The values of ``surface_speeds``: ``None`` for False, or those to
    replace in the table of the engine (none for True)."""
    if isinstance(x, (bool, np.bool_)):
        return [] if x else None
    if not isinstance(x, Mapping) or not x:
        fail_assert("surface_speeds", "Must be True, False or a dict of the values to replace", TypeError)
    values = []
    for name, value in x.items():
        if name not in _SURFACE_FACTORS + _SMOOTHNESS_SPEEDS:
            names = ", ".join(_SURFACE_FACTORS + _SMOOTHNESS_SPEEDS)
            raise ValueError(f"'surface_speeds' has no value named \"{name}\": the names are {names}.")
        is_factor = name in _SURFACE_FACTORS
        if not is_number(value) or not value > 0 or (is_factor and value > 1):
            what = "a factor above 0 and up to 1" if is_factor else "a speed above 0 km/h"
            raise ValueError(f"'surface_speeds': {name} must be {what}, not {value}.")
        values.append((name, float(value)))
    return values


def build_network(
    data_path: PathLike,
    verbose: bool = False,
    temp_dir: bool = False,
    elevation: str = "TOBLER",
    overwrite: bool = False,
    n_threads: Optional[Union[int, float]] = math.inf,
    cache: bool = False,
    street_names: bool = False,
    car_hierarchy: bool = False,
    car_only: bool = False,
    road_features: bool = False,
    surface_speeds: Union[bool, Mapping[str, float]] = False,
) -> Network:
    """Build a transport network.

    Builds a multimodal transport network from a directory with one
    OpenStreetMap extract (``.pbf``) and zero or more GTFS feeds (``.zip``),
    and optionally an elevation raster (``.tif``). The network lives in
    memory and is reused by every routing function. Nothing is written to
    ``data_path`` unless ``cache=True`` (see the Notes). The files are
    recognised by their extension in lower case only: a ``map.PBF`` or a
    ``feed.ZIP`` is ignored.

    A ``.tif`` raster in ``data_path`` gives walking and cycling times slope
    costs (``elevation="TOBLER"``, the default, or ``"MINETTI"``; never for
    cars): the raster is sampled every 10 m along each street at the nearest
    pixel, and each street's time is multiplied by the average cost of its
    slopes. Points outside the raster count as 0 m high. Without a ``.tif``
    raster the network is built with ``elevation="NONE"``.

    The raster must be a GeoTIFF with one band, north up, uncompressed or
    compressed with LZW, Deflate or PackBits (what GDAL writes by default),
    in WGS 84 longitude and latitude (EPSG:4326) or in another coordinate
    reference system whose transform peabiru reproduces exactly, given by
    its EPSG code (what GDAL writes): SIRGAS 2000 (4674), SAD69 (4618),
    Corrego Alegre 1970-72 (4225), their UTM zones used in Brazil
    (31965-31985, 6210, 6211, 5396; 29168-29172, 29187-29195; 22521-22525),
    SIRGAS 2000 / Brazil Polyconic (5880), WGS 84 / UTM (32601-32660,
    32701-32760) and WGS 84 / Pseudo-Mercator (3857). Other rasters are an
    error that says what to change, and so are a ``.prj`` file next to the
    raster, a raster whose name ends in ``.tiff`` and more than one raster.

    In a projected system, a street point within nanometres (5e-8 m, or
    2e-13 degrees) of the boundary between two pixels of different values,
    or of the raster's edge, reads the pixel that peabiru's own sines and
    cosines give, the same on every machine, and a ``UserWarning`` gives
    the number of such points (about one in a hundred million for 30 m pixels;
    reprojecting the raster to EPSG:4326 removes the ambiguity). A point
    that falls on the raster's outer edge (inside its
    envelope, past the last pixel) is an error: there is no pixel to read.
    Elevations are kept in decimetres in 16-bit integers, so
    voids and values beyond +/-3276.7 m wrap around (SRTM's -32768 voids
    become 0 m, -9999 becomes 3108.2 m, a NaN no-data value becomes 0 m);
    a ``UserWarning`` counts them and the samples equal to the raster's
    no-data value. A routing call with a scenario (``new_carspeeds``,
    ``carspeed_scale``, ``new_lts``) on a network with elevation runs
    without the slope costs, with a warning. See [Elevation](elevation.md).

    The GTFS feeds are loaded in the order in which the operating system
    lists the directory. With more than one feed that order depends on the
    file system, so the same directory can give slightly different expanded
    and arrival matrices on two machines (another stop or route for a few
    trips); on one machine the results are always the same.

    The network is not built when a GTFS feed has errors of priority
    ``"HIGH"`` (a reference to a stop, route, trip, service or agency that
    does not exist, a number that cannot be read, tables in a subfolder of
    the ``.zip``, routes without any agency): the ``RuntimeError`` names the
    feeds and points to [`get_gtfs_errors()`][peabiru.get_gtfs_errors],
    which lists the errors. A feed that cannot be loaded at all is an error
    too.

    Parameters
    ----------
    data_path : str or os.PathLike
        The directory with the ``.pbf`` file, the GTFS feeds and the
        elevation raster.
    verbose : bool, default False
        Whether to report the build of the network (on standard error).
    temp_dir : bool, default False
        Only checked; it has no effect (see the Notes).
    elevation : {"TOBLER", "MINETTI", "NONE"}, default "TOBLER"
        The slope cost function for walking and cycling when ``data_path``
        has a ``.tif`` elevation raster: Tobler's hiking function,
        Minetti's energy cost of walking, or no slope costs. Case does not
        matter.
    overwrite : bool, default False
        With ``cache=True``, ``True`` builds the network and replaces the
        cache even when the cache is valid; without effect otherwise.
    n_threads : int or math.inf, default math.inf
        The number of threads used to read the ``.pbf`` file; ``math.inf``
        (or ``None``) uses all cores.
    cache : bool, default False
        Whether to keep the network in the file ``peabiru.network`` of
        ``data_path`` and read it from there next time (see the Notes). By
        default nothing is read from or written to ``data_path``.
    street_names : bool, default False
        Whether to keep the names of the streets with the network, for
        [`street_edges()`][peabiru.street_edges] to give, and for
        [`driving_directions()`][peabiru.driving_directions] and the
        directions of [`match_trace()`][peabiru.match_trace] to use: of each
        OpenStreetMap way, its ``name``, ``ref``, ``destination``,
        ``destination:ref``, ``junction:ref`` and ``highway`` tags. It
        takes a little more memory and changes no result of the other
        functions.
    car_hierarchy : bool, default False
        Whether to prepare the car trips of
        [`driving_directions()`][peabiru.driving_directions],
        [`detailed_itineraries()`][peabiru.detailed_itineraries] and
        [`trip_options()`][peabiru.trip_options] when the network is
        built, for them to take milliseconds on a network as large as a
        country (see the Notes). The build takes longer, and the network
        more memory.
    car_only : bool, default False
        Whether to keep only the streets a car may use, for a smaller
        network on which only car trips can be computed (see the Notes).
    road_features : bool, default False
        Whether to record which streets have a toll, are ferries or are
        unpaved, and to let cars take the ferries, for car trips to say how
        many metres of each they have and to avoid them (see the Notes).
    surface_speeds : bool or dict, default False
        ``True`` slows cars down by the surface of the streets; a dict, such
        as ``{"gravel": 0.7}``, does it with some values of its table replaced
        (see the Notes).

    Returns
    -------
    Network
        The network to pass to the routing functions.

    Raises
    ------
    ValueError
        When ``data_path`` has no ``.pbf`` file or more than one,
        ``elevation`` is not one of the choices, or ``surface_speeds`` has a
        name that its table does not, or a value out of range.
    RuntimeError
        When a file cannot be read, a GTFS feed has errors of priority
        ``"HIGH"``, or the elevation raster is not one peabiru reads.

    Notes
    -----
    ``temp_dir`` is checked and has no effect, and so has ``overwrite``
    without ``cache``. More than one ``.pbf`` file is an error. In a
    projected raster, the pixel read for a point within nanometres of a
    pixel boundary is the same on every machine, with a warning that
    counts such points.

    With ``car_hierarchy=True`` the network holds a hierarchy of its streets
    for cars, with the turn costs and the turn restrictions inside, and a car
    trip is found by looking at some hundreds of places instead of up to the
    whole network. It is used by
    [`driving_directions()`][peabiru.driving_directions], by the direct car
    trips of [`detailed_itineraries()`][peabiru.detailed_itineraries] and
    [`trip_options()`][peabiru.trip_options], and by
    [`match_trace()`][peabiru.match_trace] between points more than 1 km apart.
    The travel times are the same with and without it, to the second; where
    several ways take the same time another of them may be given, so that
    streets and metres can differ. Everything else searches without it:
    [`travel_time_matrix()`][peabiru.travel_time_matrix] and the functions like
    it, [`accessibility()`][peabiru.accessibility],
    [`isochrone()`][peabiru.isochrone], car trips to and from public transport,
    and any call that changes the speeds of cars (``new_carspeeds``,
    ``carspeed_scale``). A network to which [`add_stops()`][peabiru.add_stops]
    adds stops has no hierarchy.

    The hierarchy is worth it on large networks that are kept, with
    [`save_network()`][peabiru.save_network] or ``cache=True``. It takes
    about a second more to build for a city such as Helsinki. For Brazil the
    build takes 4.6 minutes instead of 1.4, in no more memory, and the
    file has 4.8 GB instead of 1.8; the way of a trip across the country is
    then found in 1.5 milliseconds on average instead of 9 seconds. Ctrl-C
    stops the build while the hierarchy is made.

    With ``car_only=True`` the network keeps only what a car needs: the
    streets open to cars, their names (with ``street_names=True``) and their
    turn restrictions. It takes less memory, and less space when it is
    saved: of Chile, with the names and the car hierarchy, a file of 450 MB
    instead of 561; of Argentina, 1,232 MB instead of 1,320; of the streets
    of Helsinki, where more of them are paths, 65 MB instead of 117. Without the
    hierarchy, which is of car trips either way, the difference is larger:
    213 MB instead of 318 for Chile. Car trips take the same time as on a
    network of all the streets of the same ``.pbf`` file, to the second, and
    start and end at the same places; where several ways take the same time,
    another of them may be given. (Where a network also has GTFS feeds, the
    stops cut the streets they are on and the time of each part is rounded up
    to a whole second, so car trips take longer: 1.5 seconds on average in
    Helsinki, and 19, with a minute and a half at most, in Porto Alegre,
    where they pass more stops.) The edges have other ids. Whatever routes on foot, by
    bicycle or by public transport is a ``ValueError`` on such a network, and
    building one from a ``data_path`` with GTFS feeds is an error: keep the
    ``.pbf`` file in a directory without them. A ``.tif`` raster is not used,
    since slopes do not change the times of cars.

    With ``road_features=True`` the network knows which streets have a toll,
    which are ferries and which are unpaved. On such a network
    [`driving_directions()`][peabiru.driving_directions], the directions of
    [`match_trace()`][peabiru.match_trace] and
    [`detailed_itineraries()`][peabiru.detailed_itineraries] say how many
    metres of each there are, and the argument ``avoid`` of the first and the
    last keeps car trips off them. [`street_edges()`][peabiru.street_edges]
    says which streets they are, and the surface of each.

    - A toll is an OpenStreetMap way with ``toll=yes``. Toll booths on a way
      without that tag do not count.
    - Ferries are the ways with ``route=ferry``, which become streets for cars
      alone: those whose ``motorcar``, ``motor_vehicle``, ``vehicle`` or
      ``access`` tag, the first there is, lets cars on, and those with none of
      them, unless they name only people on foot or by bicycle. A crossing
      takes the time of its ``duration`` tag; without one it is made at 10 km/h
      when it is shorter than 2 km, at 20 km/h below 8 km and at 30 km/h from
      there on. So is one whose ``duration`` is not believed: it would be
      slower than 0.4 km/h (``10:00``, which is ten hours, written for ten
      minutes) or faster than 100 km/h, or the file has only a part of the way.
      These speeds and limits are peabiru's own choice. No wait is added, and
      no point is linked to a ferry. Every function may take them by car, so
      times and ways can change where there is one, with nothing to avoid.
    - Unpaved are the streets whose ``surface`` tag (or ``tracktype``, without
      it) is compacted earth, gravel or worse. A street with neither tag is
      taken for unpaved by its class and by how many streets there
      are around it: always when it is a ``track`` or ``unclassified``; when
      it is ``service``, ``residential``, ``living_street`` or ``tertiary``,
      where there are few. That is a guess.

    With ``surface_speeds=True`` cars are slower on bad surfaces, in every
    function: the speed of each street is multiplied by a factor, the lowest of
    them when its ``surface`` tag has several values, and is not above a
    highest speed by its ``smoothness`` tag. The factors are ``paved`` 1,
    ``rough_paved`` 0.9 (paving stones, sett, bricks), ``cobble`` 0.7
    (cobblestones), ``compacted`` 0.8, ``gravel`` 0.65, ``earth`` 0.55 and
    ``soft`` 0.35 (sand, mud, snow). The highest speeds, in km/h, are
    ``intermediate`` 80, ``bad`` 40, ``very_bad`` 20, ``horrible`` 10,
    ``very_horrible`` 5 and ``impassable`` 5. Streets with no tag that are
    taken for unpaved, by the rule above, count as gravel. These values are
    peabiru's own choice, not measured speeds. To replace some of them, name
    them: ``surface_speeds={"gravel": 0.7, "bad": 30}``. A factor is above 0
    and up to 1; a speed is above 0, and ``math.inf`` is no limit. Ferries keep
    their times.

    With ``cache=True`` the network is kept in the file
    ``peabiru.network`` of ``data_path`` (written as
    [`save_network()`][peabiru.save_network] writes) and read from there
    by the next call with the same inputs, in a fraction of the time of a
    build (a few hundredths of a second for a city where a build takes
    seconds). The R package and the command-line tool use the same file
    and the same rule, so they share the cache.

    The cache is used only when it was written by this version of peabiru
    from the same files with the same options: the ``.pbf`` file, the GTFS
    feeds in the order the directory lists them and, with slope costs, the
    ``.tif`` raster, each compared by its name, size and modification
    time; ``elevation``, ``street_names``, ``car_hierarchy``, ``car_only``,
    ``road_features``, ``surface_speeds``, and whether ``data_path`` holds a raster. Otherwise the network is built and the cache replaced; so is a cache
    that is cut short or damaged, which is never an error. A file replaced
    by another of the same size and the same modification time (copied
    with its times kept) is not noticed: then use ``overwrite=True``, or
    delete the file. A network read from the cache gives the same results
    as the one built, in every function. With ``verbose=True`` a line on
    standard error says whether the network was read from the cache or
    built, and why the cache was not used.

    When the cache cannot be written (a directory that is read-only, say),
    the network is built and returned with a ``UserWarning``. Builds
    running at the same time leave one whole file: each writes to a
    temporary file and renames it into place. Like
    [`save_network()`][peabiru.save_network], the cache leaves out what
    the routing functions keep in a network to make later calls faster
    (the contraction hierarchies of the travel time matrices, for
    instance, but not that of ``car_hierarchy``, which is part of the
    network); a network read from it makes them again when first needed. The
    cache is read whole; to use a network from its file, save it with
    ``save_network(mappable=True)``. The file is
    peabiru's own: keep nothing else under that name in ``data_path``.

    Examples
    --------
    >>> import peabiru
    >>> network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
    >>> network.info()["feeds"]
    ['spo_gtfs']

    Kept in the data directory and read from there the next time (here a
    copy of the sample data, in a temporary directory):

    >>> import shutil, tempfile
    >>> data = shutil.copytree(peabiru.sample_data_path(), tempfile.mkdtemp() + "/spo")
    >>> network = peabiru.build_network(data, n_threads=2, cache=True)
    >>> network = peabiru.build_network(data, n_threads=2, cache=True)
    >>> shutil.rmtree(data)
    """
    if isinstance(data_path, os.PathLike):
        data_path = os.fspath(data_path)
    assert_string(data_path, "data_path")
    if not os.path.isdir(os.path.expanduser(data_path)):
        fail_assert("data_path", f"Directory '{data_path}' does not exist")
    assert_flag(verbose, "verbose")
    assert_flag(temp_dir, "temp_dir")
    assert_string(elevation, "elevation")
    assert_flag(overwrite, "overwrite")
    assert_flag(cache, "cache")
    assert_flag(street_names, "street_names")
    assert_flag(car_hierarchy, "car_hierarchy")
    assert_flag(car_only, "car_only")
    assert_flag(road_features, "road_features")
    speeds = _surface_speeds(surface_speeds)
    threads = assign_n_threads(n_threads)

    # the elevation model
    elevation = elevation.upper()
    valid = ["TOBLER", "MINETTI", "NONE"]
    if elevation not in valid:
        raise ValueError(
            f"Invalid value for 'elevation': \"{elevation}\". Must be one of: "
            + ", ".join(f'"{v}"' for v in valid)
            + "."
        )

    data_path = os.path.realpath(os.path.expanduser(data_path))
    # R's list.files(): no hidden files
    files = sorted(f for f in os.listdir(data_path) if not f.startswith("."))
    # The inputs are found with these patterns. They are regular
    # expressions, so ".tif" also matches a name such as
    # "identificacao.csv"; any_tif keeps that loose match because it turns
    # off the swap of origins and destinations (see swap_od()).
    any_pbf = any(re.search(".pbf", f) for f in files)
    any_tif = any(re.search(".tif", f) for f in files)
    # lower case only, as the engine matches the extension
    pbf = [f for f in files if re.search(r"\.pbf$", f)]
    if not any_pbf or not pbf:
        raise ValueError(f"An OSM .pbf file is required in '{data_path}' to build a network.")
    if len(pbf) > 1:
        raise ValueError(
            f"'{data_path}' has more than one .pbf file ({', '.join(pbf)}); keep only one."
        )

    if not any_tif:
        elevation = "NONE"
        if verbose:
            print(
                f"No raster .tif files found in '{data_path}'. Using elevation = \"NONE\".",
                file=sys.stderr,
            )

    t0 = time.perf_counter()
    loaded, save_error = False, None
    if cache:
        # one rule for the validity of the cache, in the engine
        core, loaded, cache_file, reason, save_error = _peabiru.build_network_cached(
            data_path, threads, elevation, any_tif, bool(scalar(street_names)),
            bool(scalar(car_hierarchy)), bool(scalar(car_only)),
            bool(scalar(road_features)), speeds, overwrite,
        )
        if verbose and not loaded:
            print(f"Not using the cache '{cache_file}': {reason}.", file=sys.stderr)
        if save_error is not None:
            warnings.warn(
                f"The network was built but could not be kept in the cache: {save_error}.",
                stacklevel=2,
            )
    else:
        core = _peabiru.build_network(
            data_path, threads, elevation, any_tif, bool(scalar(street_names)),
            bool(scalar(car_hierarchy)), bool(scalar(car_only)),
            bool(scalar(road_features)), speeds,
        )
    # the model in use: "NONE" when no file ends in .tif (R5 finds no raster)
    network = Network(core, data_path, core.info()["elevation"], any_tif)
    for message in core.build_warnings():
        warnings.warn(message, stacklevel=2)
    if verbose:
        secs = f"{time.perf_counter() - t0:.2f}"
        if loaded:
            print(
                f"Read the network of '{data_path}' from the cache '{cache_file}' in {secs} s.",
                file=sys.stderr,
            )
        else:
            kept = " Kept in the cache." if cache and save_error is None else ""
            print(
                f"Finished building network at '{data_path}' in {secs} s.{kept}",
                file=sys.stderr,
            )
    return network
