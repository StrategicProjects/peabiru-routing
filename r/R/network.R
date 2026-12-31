#' Build a transport network
#'
#' Builds a multimodal transport network from a directory with one
#' 'OpenStreetMap' extract (`.pbf`), zero or more 'GTFS' feeds (`.zip`)
#' and, optionally, an elevation raster (`.tif`). The network lives in
#' memory and is reused by every routing function. Nothing is written to
#' `data_path` unless `cache = TRUE` (see the section "Cache"). The files
#' are recognised by their extension in lower case only: a `map.PBF` or a
#' `feed.ZIP` is ignored.
#'
#' @section Elevation:
#' A `.tif` raster in `data_path` gives walking and cycling times slope
#' costs (`elevation = "TOBLER"`, the default, or `"MINETTI"`; never for
#' cars): the raster is sampled every 10 m along each street at the nearest
#' pixel, and each street's time is multiplied by the average cost of its
#' slopes. Points outside the raster count as 0 m high. Without a `.tif`
#' raster the network is built with `elevation = "NONE"`.
#'
#' The raster must be a GeoTIFF with one band, north up, uncompressed or
#' compressed with LZW, Deflate or PackBits (what GDAL writes by default),
#' in WGS 84 longitude and latitude (EPSG:4326) or another coordinate
#' reference system given by its EPSG code (what GDAL writes) whose
#' transform is reproduced exactly: SIRGAS 2000 (4674), SAD69 (4618),
#' Corrego Alegre 1970-72 (4225), their UTM zones used in Brazil
#' (31965-31985, 6210, 6211, 5396; 29168-29172, 29187-29195; 22521-22525),
#' SIRGAS 2000 / Brazil Polyconic (5880), WGS 84 / UTM (32601-32660,
#' 32701-32760) and WGS 84 / Pseudo-Mercator (3857). Other rasters are an
#' error that says what to change, and so are a `.prj` file next to the
#' raster, a raster whose name ends in `.tiff` and more than one raster.
#'
#' Elevations are kept in decimetres in 16-bit integers:
#' voids and values beyond +/-3276.7 m wrap around (SRTM's -32768 voids
#' become 0 m, -9999 becomes 3108.2 m, a `NaN` no-data value 0 m), with a
#' warning counting them and the samples equal to the raster's no-data
#' value.
#'
#' In a system other than EPSG:4326 the pixel read for a street point
#' within nanometres (5e-8 m, or 2e-13 degrees) of the boundary between two
#' pixels, or of the raster's edge, depends on the last bits of the sines
#' and cosines of the projection. peabiru computes them itself, bit
#' for bit the same way, so the result is the same on every machine, and warns
#' once with the number of such points (about one in a hundred million for
#' 30 m pixels; reprojecting the raster to EPSG:4326 removes the
#' ambiguity). A point that falls on the raster's outer edge (inside its
#' envelope, past the last pixel) is an error, since there is no pixel to
#' read.
#'
#' A raster also turns off the swap of origins and destinations of walking
#' matrices (see [travel_time_matrix()]), and a routing call with a
#' scenario (`new_carspeeds`, `carspeed_scale`, `new_lts`) runs without the
#' slope costs, with a warning.
#'
#' @section Public transport:
#' The 'GTFS' feeds are loaded in the order in which the operating system
#' lists the directory. With more than one feed that order depends on the
#' file system, so the same directory can give slightly different expanded
#' and arrival matrices on two machines (another stop or route for a few
#' trips); on one machine the results are always the same.
#'
#' The network is not built when a 'GTFS' feed has errors of priority
#' `"HIGH"` (a reference to a stop, route, trip, service or agency that does
#' not exist, a number that cannot be read, tables in a subfolder of the
#' `.zip`, routes without any agency): the error names the feeds and points
#' to [get_gtfs_errors()], which lists the errors. A feed that cannot be
#' loaded at all is an error too.
#'
#' @section The network object:
#' The network is held in memory by the 'Rust' engine. It does not survive
#' `saveRDS()` or the end of the session (a network read back with
#' `readRDS()` is refused with an error); to keep one, write it with
#' [save_network()] and read it with [load_network()], which takes a
#' fraction of the time of building it, or build it with `cache = TRUE`.
#' More than one `.pbf` file in `data_path` is an error.
#'
#' @section Car hierarchy:
#' With `car_hierarchy = TRUE` the car trips are prepared when the network is
#' built: it then holds a hierarchy of its streets for cars, with the turn
#' costs and the turn restrictions inside, and a trip is found by looking at
#' some hundreds of places instead of up to the whole network. It is used by
#' [driving_directions()] and by the direct car trips of
#' [detailed_itineraries()] and [trip_options()]. The travel times are the
#' same with and without it, to the second; where several ways take the
#' same time another of them may be given, so that streets and metres can
#' differ.
#'
#' Everything else searches without it: [travel_time_matrix()] and the
#' functions like it, [accessibility()], [isochrone()], car trips to and
#' from public transport, [match_trace()], and any call that changes the
#' speeds of cars (`new_carspeeds`, `carspeed_scale`). A network to which
#' [add_stops()] adds stops has no hierarchy.
#'
#' It is worth it on large networks that are kept, with [save_network()] or
#' `cache = TRUE`. The hierarchy takes about a second more to build for a city
#' such as Helsinki. For Brazil the build takes 4.6 minutes instead of 1.4,
#' in no more memory, and the file has 4.8 GB instead of 1.8; the way of a
#' trip across the country is then found in 1.5 milliseconds on average
#' instead of 9 seconds. An interrupt (Ctrl-C) stops the build while the
#' hierarchy is made.
#'
#' @section Cache:
#' With `cache = TRUE` the network is kept in the file `peabiru.network`
#' of `data_path` (written as [save_network()] writes) and read from there
#' by the next call with the same inputs, in a fraction of the time of a
#' build (a few hundredths of a second for a city where a build takes
#' seconds). The 'Python' package and the command-line tool use the same
#' file and the same rule, so they share the cache.
#'
#' The cache is used only when it was written by this version of peabiru
#' from the same files with the same options: the `.pbf` file, the 'GTFS'
#' feeds in the order the directory lists them and, with slope costs, the
#' `.tif` raster, each compared by its name, size and modification time;
#' `elevation`, `street_names`, `car_hierarchy`, and whether `data_path`
#' holds a raster. Otherwise the network is built and the cache replaced; so is a cache that
#' is cut short or damaged, which is never an error. A file replaced by another of the
#' same size and the same modification time (copied with its times kept)
#' is not noticed: then use `overwrite = TRUE`, or delete the file. A
#' network read from the cache gives the same results as the one built, in
#' every function. With `verbose = TRUE` a message says whether the network
#' was read from the cache or built, and why the cache was not used.
#'
#' When the cache cannot be written (a directory that is read-only, say),
#' the network is built and returned, with a warning of class
#' `peabiru_cache_not_saved`. Builds running at the same time leave one
#' whole file: each writes to a temporary file and renames it into place.
#' Like [save_network()], the cache leaves out what the routing functions
#' keep in a network to make later calls faster (the contraction
#' hierarchies of the travel time matrices, for instance, but not that of
#' `car_hierarchy`, which is part of the network); a network read from
#' it makes them again when first needed. The file is peabiru's own: keep
#' nothing else under that name in `data_path`.
#'
#' @param data_path A string, the directory with the `.pbf` file, the
#'   'GTFS' feeds and the elevation raster.
#' @param verbose A logical. Whether to report the build of the network in
#'   messages. Defaults to `FALSE`.
#' @param temp_dir A logical, checked but without effect: nothing is
#'   downloaded or cached.
#' @param elevation A string, the slope cost function for walking and
#'   cycling when `data_path` has a `.tif` elevation raster: `"TOBLER"` (the
#'   default; Tobler's hiking function), `"MINETTI"` (Minetti's energy cost
#'   of walking) or `"NONE"` (no slope costs).
#' @param overwrite A logical. With `cache = TRUE`, `TRUE` builds the network
#'   and replaces the cache even when the cache is valid; without effect
#'   otherwise. Defaults to `FALSE`.
#' @param n_threads The number of threads used to read the `.pbf` file.
#'   Defaults to `Inf`, all cores (two under `R CMD check` when it limits
#'   the cores).
#' @param cache A logical. Whether to keep the network in the file
#'   `peabiru.network` of `data_path` and read it from there next time (see
#'   the section "Cache"). Defaults to `FALSE`: nothing is read from or
#'   written to `data_path`.
#' @param street_names A logical. Whether to keep the names of the streets
#'   with the network, for [street_edges()] to give, and for
#'   [driving_directions()] and the directions of [match_trace()] to use: of
#'   each 'OpenStreetMap' way, its `name`, `ref`, `destination`,
#'   `destination:ref`, `junction:ref` and `highway` tags. It takes a
#'   little more memory and changes no result of the other functions.
#'   Defaults to `FALSE`.
#' @param car_hierarchy A logical. Whether to prepare the car trips of
#'   [driving_directions()], [detailed_itineraries()] and [trip_options()]
#'   when the network is built, for them to take milliseconds on a network
#'   as large as a country (see the section "Car hierarchy"). The build takes
#'   longer, and the network more memory. Defaults to `FALSE`.
#'
#' @return A `peabiru_network` object to pass to the routing functions
#'   (printing it summarises the network).
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' network
#'
#' # kept in the data directory and read from there the next time: here a
#' # copy of the sample data, in a temporary directory
#' dir <- tempfile("spo-cache")
#' dir.create(dir)
#' invisible(file.copy(list.files(data_path, full.names = TRUE), dir))
#' network <- build_network(dir, n_threads = 2, cache = TRUE, verbose = TRUE)
#' network <- build_network(dir, n_threads = 2, cache = TRUE, verbose = TRUE)
#' unlink(dir, recursive = TRUE)
build_network <- function(data_path,
                          verbose = FALSE,
                          temp_dir = FALSE,
                          elevation = "TOBLER",
                          overwrite = FALSE,
                          n_threads = Inf,
                          cache = FALSE,
                          street_names = FALSE,
                          car_hierarchy = FALSE) {
  cm_assert(check_directory_exists(data_path), "data_path")
  cm_assert(check_logical(verbose), "verbose")
  cm_assert(check_logical(temp_dir), "temp_dir")
  cm_assert(check_character(elevation), "elevation")
  cm_assert(check_logical(overwrite), "overwrite")
  # one value, not NA
  assert_flag(verbose, "verbose")
  assert_flag(cache, "cache")
  assert_flag(street_names, "street_names")
  assert_flag(car_hierarchy, "car_hierarchy")
  threads <- assign_n_threads(n_threads)

  elevation <- toupper(elevation)
  valid_elev <- c("TOBLER", "MINETTI", "NONE")
  if (!elevation %in% valid_elev) {
    cli_abort_text(paste0("Invalid value for `elevation`: ", cli_val(elevation), "."),
                   c(x = paste0("Must be one of: ", cli_val(valid_elev))))
  }

  shown_path <- path.expand(data_path) # as the messages name it
  data_path <- normalizePath(path.expand(data_path), mustWork = TRUE)
  files <- list.files(data_path)
  # The inputs are looked for with these patterns. They are regular
  # expressions, so ".tif" also matches a name such as "identificacao.csv";
  # any_tif keeps that loose match (it turns off the swap of origins and
  # destinations, see swap_od()), so that one rule decides both.
  any_pbf <- length(grep(".pbf", files)) > 0
  any_tif <- length(grep(".tif", files)) > 0
  # lower case only, as the engine matches the extension
  pbf <- files[grepl("\\.pbf$", files)]
  if (!any_pbf || length(pbf) == 0) {
    cli_abort_text(paste0("An OSM '.pbf' file is required in '", shown_path,
                          "' to build a network."))
  }
  if (length(pbf) > 1) {
    stop("'", data_path, "' has more than one .pbf file (",
         paste(pbf, collapse = ", "), "); keep only one.", call. = FALSE)
  }

  if (!any_tif) {
    elevation <- "NONE"
    if (verbose) {
      message("No raster .tif files found in '", data_path,
              "'. Using elevation = \"NONE\".")
    }
  }

  t0 <- proc.time()[["elapsed"]]
  loaded <- FALSE
  if (cache) {
    # one rule for the validity of the cache, in the engine
    res <- raise_if_stopped(
      rs_build_network_cached(data_path, threads, elevation, any_tif,
                              street_names, car_hierarchy, isTRUE(overwrite))
    )
    ptr <- res$ptr
    loaded <- res$loaded
    if (verbose && !loaded) {
      message("Not using the cache '", res$path, "': ", res$reason, ".")
    }
    if (!is.null(res$save_error)) {
      warning(structure(
        class = c("peabiru_cache_not_saved", "warning", "condition"),
        list(message = paste0("The network was built but could not be kept ",
                              "in the cache: ", res$save_error, "."),
             call = NULL)
      ))
    }
  } else {
    ptr <- raise_if_stopped(
      rs_build_network(data_path, threads, elevation, any_tif, street_names,
                       car_hierarchy)
    )
  }
  # the model in use: "NONE" when no file ends in .tif (R5 finds no raster)
  network <- structure(
    list(ptr = ptr, data_path = data_path,
         elevation = rs_network_info(ptr)$elevation, has_tif = any_tif),
    class = "peabiru_network"
  )
  for (w in rs_network_build_warnings(ptr)) {
    warning(w, call. = FALSE)
  }
  if (verbose) {
    secs <- format(round(proc.time()[["elapsed"]] - t0, 2))
    if (loaded) {
      message("Read the network of '", data_path, "' from the cache '",
              res$path, "' in ", secs, " s.")
    } else {
      message("Finished building network at '", data_path, "' in ", secs, " s.",
              if (cache && is.null(res$save_error)) " Kept in the cache." else "")
    }
  }
  network
}

#' Save a network to a file and read it back
#'
#' `save_network()` writes a network built by [build_network()] to a file,
#' and `load_network()` reads it back, in this or another session, in a
#' fraction of the time it takes to build it: the streets, the public
#' transport and the walking tables between the stops (most of the work of
#' a build) are read as they were written. A network read back gives the
#' same results as the one that was saved, in every function.
#'
#' This is the way to keep a network: the object [build_network()] returns
#' points to memory held by the 'Rust' engine, which `saveRDS()` and
#' `save()` do not write. `build_network(cache = TRUE)` does it for you,
#' keeping the network in a file of the data directory and reading it
#' from there while the data stay the same.
#'
#' @section The file:
#' The file is in a binary format of peabiru's own, the same in the 'R',
#' 'Python' and 'JavaScript' packages and on every platform, so a network
#' saved from one can be read in another. It holds a format version and
#' the version of peabiru that wrote it, and it is checked when read: a
#' file that is not a saved network, that is cut short or damaged, or that
#' was written in another version of the format, is an error and never a
#' network that fails later. The format may change from one release of
#' peabiru to the next; the error then names both versions, and the
#' network has to be built again and saved with the version in use. Keep
#' the `.pbf` and 'GTFS' files: they remain the source of the network.
#'
#' A network built with `street_names = TRUE` keeps its names in the file,
#' which is then in format 2; one built with `car_hierarchy = TRUE` keeps the
#' hierarchy, in format 3, with or without names; any other is in format 1.
#' peabiru 0.1.10 and earlier read format 1 only.
#'
#' The file is about as large as the network is in memory (tens of
#' megabytes for a city with public transport). What the routing functions
#' keep in a network to make later calls faster is not saved; a network
#' read back makes it again when first needed, as one just built does.
#'
#' @param network A network built by [build_network()] (or read by
#'   `load_network()`).
#' @param path A string, the file to write or to read. `save_network()`
#'   creates it, or replaces it if it exists; its directory must exist.
#'
#' @return `save_network()` returns `path`, invisibly. `load_network()`
#'   returns a `peabiru_network` object, as [build_network()] does, with
#'   the `data_path` of the network that was saved.
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' path <- tempfile(fileext = ".network")
#' save_network(network, path)
#'
#' # in another session, or later in this one
#' network <- load_network(path)
#' network
#' unlink(path)
save_network <- function(network, path) {
  assert_network(network)
  cm_assert(check_string(path), "path")
  path <- path.expand(path)
  if (dir.exists(path)) {
    stop("'", path, "' is a directory: `path` must name a file.", call. = FALSE)
  }
  rs_save_network(network$ptr, path)
  invisible(path)
}

#' @rdname save_network
#' @export
load_network <- function(path) {
  cm_assert(check_string(path), "path")
  path <- path.expand(path)
  if (!file.exists(path) || dir.exists(path)) {
    stop("File '", path, "' does not exist.", call. = FALSE)
  }
  ptr <- rs_load_network(path)
  info <- rs_network_info(ptr)
  # what build_network() knew about the directory, kept with the network;
  # a file written without them (by the engine alone) has no directory, and
  # a raster if it has slope costs
  data_path <- rs_network_note(ptr, "data_path")
  has_tif <- rs_network_note(ptr, "has_tif")
  network <- structure(
    list(ptr = ptr,
         data_path = if (is.null(data_path)) NA_character_ else data_path,
         elevation = info$elevation,
         has_tif = if (is.null(has_tif)) info$elevation != "NONE" else identical(has_tif, "true")),
    class = "peabiru_network"
  )
  for (w in rs_network_build_warnings(ptr)) {
    warning(w, call. = FALSE)
  }
  network
}

#' @export
print.peabiru_network <- function(x, ...) {
  cat("<peabiru_network>\n")
  cat("  data path: ", x$data_path, "\n", sep = "")
  if (!rs_network_valid(x$ptr)) {
    cat("  (no longer valid: build it again, or keep it with save_network() ",
        "and read it with load_network())\n", sep = "")
    return(invisible(x))
  }
  info <- rs_network_info(x$ptr)
  cat("  streets:   ", format(info$vertices, big.mark = ","), " vertices, ",
      format(info$edges, big.mark = ","), " edges",
      if (info$street_names && info$car_hierarchy) {
        ", with street names and the car hierarchy"
      } else if (info$street_names) {
        ", with street names"
      } else if (info$car_hierarchy) {
        ", with the car hierarchy"
      } else {
        ""
      }, "\n", sep = "")
  if (length(info$feeds) == 0) {
    cat("  transit:   none (no GTFS feed)\n")
  } else {
    cat("  transit:   ", length(info$feeds), " feed(s) (",
        paste(info$feeds, collapse = ", "), "), ",
        format(info$stops, big.mark = ","), " stops, ",
        format(info$patterns, big.mark = ","), " patterns, ",
        format(info$services, big.mark = ","), " services",
        if (info$frequencies) ", frequency-based trips" else "", "\n", sep = "")
  }
  cat("  elevation: ", x$elevation, "\n", sep = "")
  invisible(x)
}
