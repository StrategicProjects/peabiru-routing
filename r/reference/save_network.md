# Save a network to a file and read it back

`save_network()` writes a network built by
[`build_network()`](build_network.md) to a file, and `load_network()`
reads it back, in this or another session, in a fraction of the time it
takes to build it: the streets, the public transport and the walking
tables between the stops (most of the work of a build) are read as they
were written. A network read back gives the same results as the one that
was saved, in every function.

## Usage

``` r
save_network(network, path)

load_network(path)
```

## Arguments

- network:

  A network built by [`build_network()`](build_network.md) (or read by
  `load_network()`).

- path:

  A string, the file to write or to read. `save_network()` creates it,
  or replaces it if it exists; its directory must exist.

## Value

`save_network()` returns `path`, invisibly. `load_network()` returns a
`peabiru_network` object, as [`build_network()`](build_network.md) does,
with the `data_path` of the network that was saved.

## Details

This is the way to keep a network: the object
[`build_network()`](build_network.md) returns points to memory held by
the 'Rust' engine, which
[`saveRDS()`](https://rdrr.io/r/base/readRDS.html) and
[`save()`](https://rdrr.io/r/base/save.html) do not write.
`build_network(cache = TRUE)` does it for you, keeping the network in a
file of the data directory and reading it from there while the data stay
the same.

## The file

The file is in a binary format of peabiru's own, the same in the 'R',
'Python' and 'JavaScript' packages and on every platform, so a network
saved from one can be read in another. It holds a format version and the
version of peabiru that wrote it, and it is checked when read: a file
that is not a saved network, that is cut short or damaged, or that was
written in another version of the format, is an error and never a
network that fails later. The format may change from one release of
peabiru to the next; the error then names both versions, and the network
has to be built again and saved with the version in use. Keep the `.pbf`
and 'GTFS' files: they remain the source of the network.

The file is about as large as the network is in memory (tens of
megabytes for a city with public transport). What the routing functions
keep in a network to make later calls faster is not saved; a network
read back makes it again when first needed, as one just built does.

## See also

Other network functions: [`build_network()`](build_network.md),
[`check_transit_availability()`](check_transit_availability.md),
[`find_snap()`](find_snap.md),
[`get_gtfs_errors()`](get_gtfs_errors.md),
[`street_network_bbox()`](street_network_bbox.md),
[`street_network_to_sf()`](street_network_to_sf.md),
[`transit_network_to_sf()`](transit_network_to_sf.md),
[`transit_patterns()`](transit_patterns.md),
[`transit_supply()`](transit_supply.md),
[`transit_vehicles()`](transit_vehicles.md)

## Examples

``` r
data_path <- system.file("extdata/spo", package = "peabiru")
network <- build_network(data_path, n_threads = 2)
path <- tempfile(fileext = ".network")
save_network(network, path)

# in another session, or later in this one
network <- load_network(path)
network
#> <peabiru_network>
#>   data path: /Users/leite/Github/peabiru-routing/.claude/scratch/sessao-1112/ns/rlib-0110/peabiru/extdata/spo
#>   streets:   2,609 vertices, 5,518 edges
#>   transit:   1 feed(s) (spo_gtfs), 654 stops, 36 patterns, 6 services, frequency-based trips
#>   elevation: NONE
unlink(path)
```
