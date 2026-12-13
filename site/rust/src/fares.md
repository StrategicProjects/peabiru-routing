# Fares and Pareto frontiers

A `FareStructure` is a rule-based fare structure, with its values as
doubles (`Inf` included): the global settings
(`max_discounted_transfers`, `transfer_time_allowance` in minutes,
`fare_cap`), one `FarePerType` per fare type, one `FarePerTransfer` per pair
of types with a discounted transfer, and one `FarePerRoute` per GTFS route
(matched by `agency_id` and `route_id`).

```rust,ignore
pub fn setup_fare_structure(network: &Network, base_fare: f64, by: &str)
    -> Result<FareStructure, RouteError>;
pub fn read_fare_structure(bytes: &[u8], encoding: &str) -> Result<FareStructure, RouteError>;
pub fn write_fare_structure(s: &FareStructure) -> Result<Vec<u8>, RouteError>;
```

`setup_fare_structure` makes one where every ride and every discounted
transfer costs `base_fare`, with one fare type per mode (`by = "MODE"`), per
agency (`"AGENCY_ID"`, `"AGENCY_NAME"`) or a single `GENERIC` type; change
its fields to follow a city's rules. `read_fare_structure` and
`write_fare_structure` read and write the bytes of a fare structure `.zip` file: five
CSV files in `data.table::fwrite()`'s format, the file format of the R,
Python and JavaScript packages.

## Routing with fares

Set `TransitParams::fare_structure` (and `max_fare`) to route with fares:
the matrix functions then keep, for each pair, the fastest trip that costs
no more than `max_fare`. Accessibility takes the same fields.

```rust,ignore
let mut p = peabiru_core::TransitParams::default();
p.date = 20190513;
p.departure_time = 14 * 3600;
p.fare_structure = Some(std::sync::Arc::new(peabiru_core::read_fare_structure(&bytes, "UTF-8")?));
p.max_fare = 4.8;
let m = peabiru_core::transit_travel_time_matrix(&network, &o, &d, &p)?;
```

With a fare structure, public transport is routed by
the multi-criteria router (McRAPTOR), which keeps at each stop the trips
that are faster or cheaper than the others (compared by fare paid and
transfer allowance left) and prices them with the rule-based fare
calculator, over `time_window x
draws_per_minute` departure times sampled in the window (seeded from the
origin), instead of RAPTOR at every minute. The numbers
of a structure are read as written
with four decimals, fares into 32-bit floats and counts into
32-bit integers, and the calculator works in integer cents.

A frequency-based trip (GTFS `frequencies.txt`) is boarded at its first
vehicle after the traveller is ready at the stop, in whichever of its
periods that vehicle runs, with the vehicles of each period placed by the
draw's random offset as without fares; every trip of a pattern is tried,
as trips of one pattern may run at different speeds. When no fare limit
binds, the travel times are those without fares up to the sampling of the
departure times.

`pareto_frontier` routes the matrix once per fare
cutoff, and per destination and percentile a row at each cutoff where the
travel time changes. `detailed_itineraries` takes the same structure in
`ItineraryParams::fare_structure` (and routes with McRAPTOR then, as it
does with `shortest_path = false`); its itineraries get `total_fare` and
each leg `cumulative_fare` (see [Detailed itineraries](itineraries.md)).

Fares follow the rules of the structure. A structure that names a fare
calculator instead (a JSON structure with a `type`) is not supported: it is
an error.

## Example

```rust,ignore
{{#include ../../../crates/peabiru-core/examples/fares.rs}}
```

On the São Paulo sample, a few kilometres across, walking is as fast as any
paid trip from the first point, and no budget changes the times:

```text
type SUBWAY  fare 5.00
type BUS     fare 5.00
type RAIL    fare 5.00
9 transfer rules, 19 routes, at most 1 discounted transfers within 120 min
max_fare    0: 27 destinations, median 25 min
max_fare    5: 27 destinations, median 25 min
max_fare  inf: 27 destinations, median 25 min
```

On the Porto Alegre sample (the directory of the
[itineraries example](itineraries.md#example)), with the fare structure
that comes with it as the second argument (`fares/fares_poa.zip`),
one fare buys most of the time saved, and a second one more for some
destinations:

```text
type BUS     fare 4.80
type RAIL    fare 4.50
3 transfer rules, 117 routes, at most 1 discounted transfers within 60 min
max_fare    0: 14 destinations, median 26 min
max_fare    5: 15 destinations, median 16 min
max_fare  inf: 15 destinations, median 16 min

to bus_central_station: 21 min for 0.00 13 min for 5.00
to gasometer_museum: 26 min for 0.00 12 min for 5.00
to farroupilha_park: 31 min for 0.00 17 min for 5.00
to moinhos_de_vento_hospital: 37 min for 0.00 26 min for 5.00 24 min for 10.00
to farrapos_station: 82 min for 0.00 21 min for 5.00
to iguatemi_shopping_center: 59 min for 5.00 49 min for 10.00
to praia_de_belas_shopping_center: 44 min for 0.00 21 min for 5.00
to beira_rio_stadium: 77 min for 0.00 32 min for 5.00
to ufrgs: 21 min for 0.00 16 min for 5.00
to pucrs: 114 min for 0.00 44 min for 5.00 35 min for 10.00
```

## Trip options

To see every trip worth considering between two points, faster or cheaper, with fewer transfers or less walking, and not only the fastest one, see `trip_options`, peabiru's own multi-criteria planner: [Trip options](trip-options.md).
