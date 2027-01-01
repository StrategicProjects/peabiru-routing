# Inspecting a network

These functions report what the network holds (the packages'
`find_snap()`, `street_network_bbox()`, `street_network_to_sf()`,
`street_edges()`, `transit_network_to_sf()` and `check_transit_availability()`):

| Function | What it gives |
|---|---|
| `find_snap(network, points, radius_m, mode)` | where each point meets the streets open to `mode`: the snapped point and its distance, or `None` |
| `network.street().bbox()` | the box of the street network, `[xmin, ymin, xmax, ymax]` |
| `street_vertices(network)` | the street vertices, with their position and park-and-ride flag |
| `street_edges(network)` | the directed street edges: OSM way id, street class, length, permissions, car speed, level of traffic stress, line |
| `street_edge_attributes(network, edge_ids)` | for the edges asked for: name, number, destination, exit, `highway` tag, class, roundabout, ramp, length, and on a network with road features surface, toll, ferry and unpaved |
| `transit_stops(network)` | the stops, with their position on the streets and whether they are linked to them |
| `transit_routes(network)` | one row per trip pattern: agency, route ids and names, mode, line |
| `transit_service_dates(network)` | the dates on which some service runs |
| `network.transit()?.n_services_active_on(date)` | how many services run on a date |

The rows come in a fixed order, the same on every machine (for the street
vertices, that of a hash set of their indices, not ascending).

## The 180th meridian

Longitude 180 is an edge of the map. The ways of OpenStreetMap end at it, on
both sides, and peabiru does not join them: a point meets only streets on
its own side, and no trip goes from one side to the other, on foot, by
bicycle or by car, not even on Taveuni in Fiji, which the meridian cuts in
two. A street that a file made elsewhere draws across it in one piece is not
supported: points do not meet it, and a car trip over it may not be the
fastest. The bounding box of a network with streets on both sides (New
Zealand with the Chatham Islands, Fiji, Russia) goes round the world, and
the travel time surfaces that isochrone polygons are made from are refused,
with an error, when their grid would be too large.

## The names of the streets

A network built with `BuildOptions::street_names = true` keeps the names of
its streets, and `street_edge_attributes` gives them for the edges of an
itinerary, `ItineraryLeg::edge_ids`:

```rust,ignore
let mut options = BuildOptions::default();
options.street_names = true;
let network = build_from_dir("data/spo", &options)?;
let table = street_edge_attributes(&network, &[83, 172])?;
for i in 0..table.edge_id.len() {
    println!("{:?} to {:?}, {} m", table.name[i], table.destination[i], table.length_m[i]);
}
```

On a network built without them the texts are `None` and `ramp` is false;
`network.has_street_names()` says which it is.

## The hierarchy of the car trips

A network built with `BuildOptions::car_hierarchy = true` holds a hierarchy
of its streets for cars, with the turn costs and the turn restrictions
inside. `driving_directions`, `osrm_route` and the direct car trips of
`detailed_itineraries` and `trip_options` then find a way by looking at some
hundreds of places instead of up to the whole network, with the same times;
the matrices, accessibility, isochrones and `match_trace` do not use it, nor
do calls that change the speeds of cars. For Brazil the build takes 4.6
minutes instead of 1.4 and the saved network 4.8 GB instead of 1.8, and a
trip across the country is found in 1.5 milliseconds on average instead of 9
seconds. `BuildOptions::cancel` stops the build while the hierarchy is made,
and `network.has_car_hierarchy()` says whether a network has it.

## Networks used from their file

`network.save_mappable(path)` writes a network that `Network::open(path)` uses
where it is: the file is mapped into memory, and the streets, their names and the car
hierarchy are looked at in it as a call needs them. The network of Chile, with its
hierarchy, opens in 4 milliseconds instead of being read in 0.9 seconds, and its
first directions take 3 MB of memory and 105 MB of pages of the file instead of 1.1 GB.
Opening checks the header and the lengths of the tables; `network.verify()` checks
all of the file, and is worth calling once after a copy or a download. It finds
damage, and cannot tell a file made up on purpose: whoever distributes network files
should publish a cryptographic hash of them (such as SHA-256) or sign them. The file must
not be written to or cut short while a network uses it. `Network::open_bytes` does
the same with bytes that the caller holds or mapped, and `Network::load` reads any
saved network whole.

`BuildOptions::car_only = true` keeps only the streets a car may use, for a smaller
network: by 20% for Chile with its hierarchy, and by a third without it. Car trips
take the same time as on all the streets of the same `.pbf` file; other modes and public transport are an error.
`network.is_car_only()` says whether a network was built so.

## Tolls, ferries and unpaved streets

`BuildOptions::road_features = true` makes a network know which streets have a toll
or are unpaved, and adds the ferries that take cars. `DrivingParams::avoid` and
`ItineraryParams::avoid` then keep car trips off any of
[`RoadFeature`](api/peabiru_core/enum.RoadFeature.html); maneuvers and direct car
itineraries have the metres of each, and `not_avoided` what had to be given up.
`network.has_road_features()` says whether a network was built so, and
`BuildOptions::untagged_streets` replaces the rule for the streets with no tag of
their surface. `BuildOptions::surface_speeds` slows cars down by the surface of the
streets, with the values of
[`SurfaceSpeeds`](api/peabiru_core/struct.SurfaceSpeeds.html), which are this
project's own choice.

On such a network `street_edge_attributes` also has the columns `surface` (the name of
one of the first seven fields of `SurfaceSpeeds`, or `None` where the tags do not say
it), `toll`, `ferry` and `unpaved`, which `avoid` goes by; on any other they are `None`.
A street taken for unpaved by that rule is `unpaved` with no `surface`.

## GTFS errors

`gtfs_errors(name, zip_bytes)` lists the errors conveyal's gtfs-lib records
while loading a feed: per error its
table (`file()`), `line()`, `error_type()`, `field()`, `id()` and
`priority()` (`High`, `Medium`, `Low` or `Unknown`). Every check of
gtfs-lib's table loaders and post-load validation is made; the rows are
listed by table, in gtfs-lib's loading order, then by line.
`gtfs_files_in_dir` gives the feeds of a directory in the order they are
loaded.

## Feeds with errors of priority HIGH

`build_from_dir` and `build_from_bytes`
fail when a feed has an error of priority `HIGH`, or is one gtfs-lib cannot
load at all. `NetworkError::high_priority_gtfs_errors()` then gives each
such feed with its number of `HIGH` errors. With
`BuildOptions::ignore_gtfs_errors = true` the feeds are not checked: the
network is built from what can be read, leaving out trips that refer to
stops or routes that do not exist, and `Network::build_warnings()` says
which feeds had such errors.

## Example

```rust,ignore
{{#include ../../../crates/peabiru-core/examples/inspect.rs}}
```

On the São Paulo sample:

```text
point 89a8100c00fffff snaps to (-23.556435, -46.628960), 13.7 m away
point 89a8100c007ffff snaps to (-23.557701, -46.631974), 9.5 m away
point 89a8100c077ffff snaps to (-23.553252, -46.628872), 0.8 m away
bbox: lon -46.6477 to -46.6113, lat -23.5653 to -23.5371
streets: 1937 vertices, 5222 directed edges (1680 open to cars), 299.7 km
transit: 654 stops (148 linked to the streets), 36 patterns {"BUS": 10, "RAIL": 14, "SUBWAY": 12}
service from 20080101 to 20200501 (4505 dates); on 2019-05-13, 3 of 6 services run
spo_gtfs.zip: {("MEDIUM", "DuplicateKeyError"): 7}
```

With the same feed without its `agency.txt`, the build is refused, and the
example builds it again with `ignore_gtfs_errors` (the directory's path is
shortened to `<dir>` here):

```text
refused: high priority GTFS errors found in <dir>/spo_gtfs.zip (20 errors); network build failed
built anyway: GTFS feed 'spo_gtfs.zip': it has no agency.txt. A network is built from this feed only because GTFS errors are ignored.
...
spo_gtfs.zip: {("HIGH", "NoAgencyInFeedError"): 19, ("HIGH", "ReferentialIntegrityError"): 1, ("MEDIUM", "DuplicateKeyError"): 6, ("MEDIUM", "MissingTableError"): 1}
```
