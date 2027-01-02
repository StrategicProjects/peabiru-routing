# Changelog

Changes of the Rust crate `peabiru-core`, the command-line tool, and the
Python and JavaScript packages. The R package has its own `r/NEWS.md`.

## Unreleased

### Street names on the network (all packages)

- A network can keep the names of its streets:
  `build_network(street_names = TRUE)` (`streetNames: true` in JavaScript,
  `BuildOptions::street_names` in the core, `--street-names` on the command
  line; off by default) keeps, of each OpenStreetMap way, its `name`, `ref`,
  `destination`, `destination:ref`, `junction:ref` and `highway` tags.
  `destination:forward` and `destination:backward` (and
  `destination:ref:forward`, `destination:ref:backward`) give each direction
  of a street; a plain `destination` counts for the only direction cars may
  take, and is left out where they may take both or neither. The names
  follow the streets that transit stops and park-and-rides split, and the
  networks derived by a scenario.
- `street_edges()` (`streetEdges()` in JavaScript,
  `street_edge_attributes()` in the core) gives, for a list of street edges
  such as the `edge_id_list` of an itinerary with `osm_link_ids = TRUE`,
  which it takes as it is written there, one row each: `edge_id`, `osm_id`, `name`,
  `ref`, `destination`, `destination_ref`, `junction_ref`, `highway`,
  `class`, `roundabout`, `ramp` (a `highway` that ends in `_link`) and
  `length_m`. An id that is not an edge of the network is an error. On a
  network without names the texts are missing and `ramp` is false, with a
  warning. `peabiru street-edges NETWORK --edge-ids 12,14,20` writes the
  table as CSV.
- Whether a network has names: `info()` gains `street_names` in Python and
  JavaScript, printing a network says so in R and Python, and the core has
  `Network::has_street_names()`.
- **Saved networks**: a network with names is saved in format 2, which is
  format 1 with one more section and another checksum; peabiru 0.1.10 and
  earlier refuse it. A network without names is saved in format 1, the same
  bytes as before, and both formats are read. The cache of a build with names
  does not stand for one without, nor the other way round.
- Without the option no result, array or file changes; with it, no result of
  any other function does.

### Driving directions (all packages)

- `driving_directions()` in the core and `peabiru directions` on the command
  line give what a driver is told along the fastest car trip of each pair, one
  row per maneuver: `type` (`depart`, `turn`, `continue`, `new name`, `merge`,
  `on ramp`, `off ramp`, `fork`, `end of road`, `roundabout`, `exit
  roundabout`, `arrive`) and `modifier` (`slight left`, `right`, `uturn`, ...),
  in the words of OSRM's route steps; the number of the exit of a roundabout,
  not counting the service ways passed (`highway=service`); the name, number
  and destinations of the street after the maneuver; the metres, seconds and
  line to the next one; the bearings before and after it, and where it
  happens. The core also gives the streets that meet there and which of them a
  car may take (`ManeuverJunction`).
- Each point meets the nearest street that a car may use, one-way streets
  included, and leaves or enters a one-way street in its direction only.
  A destination at the junction where a one-way street starts or ends is
  reached with the junction, without a turn onto the street; one on a one-way
  street that no trip gets to within the time limits meets the nearest street
  with two ways instead. A car whose origin meets its street at a junction
  leaves by any of the streets there, unless a bearing picks one.
  Motorways, tunnels and covered ways are not met, as in the itineraries and
  matrices.
  `detailed_itineraries()`, matrices, accessibility and isochrones go on
  meeting the nearest street with two ways: the way of the directions is that
  of the car itinerary where both points meet the same streets by either rule
  and the origin is at no junction. Near one-way streets they can differ, and
  from a junction the itinerary, which leaves along the street that the point
  meets, can take longer.
- A bend where no other street meets is not told, nor is going straight on,
  nor staying on a road that a ramp leaves; ramps are the links of motorways
  and trunk roads, and those of lesser roads are streets to turn onto;
  slip lanes, divided roads and staggered crossings are one maneuver or
  none; a new street name is told when the street is followed for 200 m or
  more and does not keep its number. Nothing is told at a junction less than
  1 m from where the drive starts or ends.
- The distances, the durations and the lines are of what is driven: the metres
  and the seconds along the streets, from where the origin meets its street to
  where the destination meets its own, in the table and in OSRM's format. The
  way between each point and its street is in none of them. The itinerary and
  the travel time matrices, which do not change, count it, on foot at
  `walk_speed`, so their times are longer for points away from a street; the
  itinerary also has its metres, and the whole of its first and last street
  segments.
- The time limits (`max_trip_duration`, `max_car_time`) are of the time driven
  as well: a pair has maneuvers when their durations add up to the limit or
  less. In the itineraries and the matrices the same parameters go on being of
  the time from point to point. `walk_speed` changes neither the pairs that
  have directions nor their seconds.
- The network must have street names (`BuildOptions::street_names`,
  `--street-names`); it is an error otherwise. The scenarios of car speeds
  apply.
- `driving_directions()` in R and Python and `drivingDirections()` in
  JavaScript give the same table, with the line of each maneuver (`sf`,
  GeoDataFrame, GeoJSON) unless `drop_geometry` is set, for pairs of points
  or `all_to_all`. With `format = "osrm"` they give, per pair, the answer of
  `osrm_route()` below: a column `osrm` of JSON texts in R and Python, parsed
  objects in JavaScript; `geometry` and `driving_side` are arguments of that
  format alone.
- `osrm_route()` in the core and `peabiru directions --format osrm` write the
  maneuvers of a pair in JSON as the steps of OSRM's route answer, for the
  programs that read those: waypoints, one route with one leg, and per step
  the maneuver, the junction, the street, its number, destinations and exits.
  The lines are `polyline6`, `polyline` or `geojson`; `driving_side` is only
  reported. A pair without a trip gives the code `NoRoute`. The command
  writes one JSON object per line and pair, with the ids. Not written: text
  or voice instructions, annotations, lanes, the types `rotary` and
  `roundabout turn`, and the distance from a point to its street. Where the
  steps differ from those OSRM gives is in the documentation of
  `osrm_route()`.

### Map matching (all packages)

- `match_trace()` in the core and `peabiru match` on the command line find the
  streets that lines, or the points of GPS traces, follow by car. A trace comes
  back in stretches: along the streets, with the metres and the seconds driven,
  the line and every street edge in order (`edge_ids`, for
  `street_edge_attributes()`), and gaps, where it is on no street and keeps the
  line it came with. Each point has its edge, the metres along it and to it,
  and its place there. A stretch goes from the place of its first point to that
  of its last, and points that noise puts beyond them are held there. On a
  network with street names, `MatchParams::directions` (`--table directions`)
  adds the maneuvers of each stretch, as `driving_directions()` gives them.
- The way is the most likely one by a hidden Markov model over the places
  within `radius` metres of the points (default 50), for points with errors
  of `gps_accuracy` metres (their standard deviation, default 10), by the
  fastest routes between them with the turn costs and restrictions of the
  network. Traces may have points from a few metres to some kilometres apart.
  The scenarios of car speeds apply. Only the car is supported; another
  `mode` is an error.
- `read_traces()` reads the tracks and routes of a GPX file, the lines and
  `gx:Track`s of a KML file and the lines of a GeoJSON file, with readers of
  its own that say the file and the byte of what they cannot read;
  `traces_from_bytes()` does it from memory. GeoJSON whose `crs` names SIRGAS
  2000, SAD69, Corrego Alegre 1970-72, a UTM zone of these or of WGS 84, Brazil
  Polyconic or Pseudo-Mercator is converted to WGS 84 (SAD69 by the shift of
  EPSG:15485, `-67.35, 3.88, -38.22`, as PROJ does in Brazil); any other `crs`,
  or one that is a link, is an error, and nothing that a file points to is
  opened. `peabiru match --trace` takes those and CSV points, as R and Python
  do: every row has as many fields as the header (but for the row names that R
  writes), or it is an error that names the row. Times are not read, nor are
  KMZ files.
- `osrm_match()` and `peabiru match --format osrm` write a matched trace in
  JSON in the shape of OSRM's match answer: a route per stretch along the
  streets and a tracepoint per point, `null` in the gaps; `NoMatch` for a
  trace on no street. `confidence`, `alternatives_count` and `hint` are not
  written.
- `match_trace()` in R and Python and `matchTrace()` in JavaScript give the
  same: `output = "route"` (the default), `"points"` or `"directions"`, with
  the lines as `sf`, GeoDataFrame or GeoJSON unless `drop_geometry` is set,
  and `format = "osrm"` with the directions. They take a table of points
  (`lon`, `lat`, `trace_id`), lines (`sf`, GeoDataFrame, GeoSeries, shapely or
  a GeoJSON object) or a file: in R and Python the path of a `.gpx`, `.kml`,
  `.geojson` or `.csv`, in JavaScript the name and the bytes of a `.gpx`,
  `.kml` or `.geojson`. A trace on no street gives a warning, and so do
  geometries that are no lines, which are left out.
- `read_trace()` (`readTrace()` in JavaScript) gives the points of the traces
  of a file as a table.
- No other result changes.

### Car hierarchy: car trips across a country in milliseconds (all packages)

- A network can be built with a hierarchy of its car trips:
  `build_network(car_hierarchy = TRUE)` (`carHierarchy: true` in JavaScript,
  `BuildOptions::car_hierarchy` in the core, `--car-hierarchy` on the command
  line; off by default), a contraction hierarchy with the turn costs and turn
  restrictions inside. `driving_directions()`, `osrm_route()` and the direct
  car trips of `detailed_itineraries()` and `trip_options()` then look at some hundreds
  of places instead of up to the whole network, and do without the tables
  the search makes on its first trip in a process.
- The times are those of the search, to the second, with the same time
  limits. Of several ways that take the same time, another one may be given,
  so that streets and metres can differ.
- Scenarios that change the speeds of cars are searched as before, as are
  car legs to and from public transport; matrices, accessibility and
  isochrones do not use the hierarchy. `match_trace()` uses it between points
  more than 1 km apart, to know how far the next one is, with the same result
  as without it and without the tables of the whole network. A transit scenario that adds
  stops to the streets gives a network without it.
- Whether a network has it: `info()` gains `car_hierarchy` in Python and
  JavaScript, printing a network says so in R and Python, and there are
  `Network::has_car_hierarchy()` in the core and the line `car hierarchy` of
  `peabiru info`.
- `BuildOptions::cancel` stops a build while it makes the hierarchy
  (`NetworkError::is_cancelled()`), as do an interrupt in R and Ctrl-C in
  Python and on the command line. In JavaScript `buildNetwork()` has no
  `signal`, and cannot be given up.
- In WebAssembly the streets of Helsinki take 8.4 s to build instead of 5.1,
  and 218 MB of memory instead of 136 in each worker; a trip takes 0.4 ms on
  average instead of 13.
- **Saved networks**: a network with the hierarchy is saved in format 3, with
  three more sections; earlier versions refuse it. Without it, the file is the
  same as before, and all formats are read. The cache of a build with it
  does not stand for one without, nor the other way round.
- The hierarchy of a file is checked when it is read, in a time that grows with
  the size of the file whatever is in it: a file made up to take long, with one
  place that most of the hierarchy goes round by, does not.
- The network of Brazil takes 4.6 minutes to build instead of 1.4, in no more
  memory, and its file is of 4.8 GB instead of 1.8; a trip across the country
  then takes 1.5 ms instead of 9 s, and the first one of a process 13 s
  instead of 36, most of it reading the file. `bench/car-hierarchy/` has the
  numbers of Chile, Argentina and Brazil.
- Reading a saved network from a file takes less memory, with the hierarchy
  or without (4.5 GB instead of 5.7 at the peak for Brazil without it).
- Without the option no result, array or file changes.

### Saved networks used from their file, and networks for cars alone (all packages)

- `save_network(mappable = TRUE)` in R and Python, `toBytes({ mappable: true })`
  in JavaScript, `Network::save_mappable()` in the core and `--save-network
  FILE --mappable` on the command line save a network so that it is used where
  it is. `load_network()` (`Network::open()` in the core), and every command
  given such a file, map it into memory: the streets, their names and the car
  hierarchy are not read but looked at as a call needs them. Loading takes a few
  milliseconds for a city and for a country, and the memory is that of the
  parts in use, which the system takes back when it needs it. The results are
  those of the network read whole, in every function. Public transport, if
  the network has any, is still read into memory.
- `verify_network()` in R and Python, `verifyNetwork()` in JavaScript,
  `Network::verify()` in the core and `peabiru verify FILE` check all of a
  saved network, of any format, for after a copy or a download: loading a
  mappable one checks its header and the lengths of its tables, not the numbers in
  them. A damaged file that was not verified may give an error, a wrong answer or a
  panic, and never a read outside of the file. They find damage, and cannot
  tell a file made up on purpose: whoever distributes network files should
  publish a cryptographic hash of them (such as SHA-256) or sign them. The
  file must not be written
  to or cut short while it is in use; saving a network over its own file is
  safe. `Network::load()` reads such a file whole, checked as any other.
- Files are mapped on 64-bit macOS, iOS, Linux, Android and BSD; on Windows
  they are read whole. In JavaScript, where nothing can be mapped, the bytes
  are used in the one copy that the WebAssembly module takes: the streets of
  Helsinki with the car hierarchy take 118 MB instead of 218.
  `Network::to_mappable_bytes()` and `Network::open_bytes()` do this in the
  core.
- `build_network(car_only = TRUE)` (`carOnly: true` in JavaScript,
  `BuildOptions::car_only` in the core, `--car-only` on the command line)
  keeps only the streets a car may use, their names and turn restrictions. Car
  trips and directions take the same time as on a network of all the streets
  of the same `.pbf` file (of ways that take the same time, another may be
  given); edges have other ids.
  Other modes and public transport give an error on it, and so do GTFS feeds
  when it is built. `info()` gains `car_only` in Python and JavaScript, printing
  a network says so in R and Python, and the core has `Network::is_car_only()`.
- `peabiru info FILE --sections` lists what the space of a saved network goes to.
- **Saved networks**: format 4 is the one used from its file, written only
  when asked for. A network for cars alone is otherwise written in format 3,
  with a mark that earlier versions refuse. Format 1 is written, byte for
  byte, as before, and all four are read. The cache of a build for cars alone
  does not stand for one of all streets, nor the other way round, and is kept
  in the formats that are read whole.
- A saved network that says it has as many GTFS tables or trips as a number can
  count is refused with an error. Reading one, made up or damaged in two places
  at once, panicked, in every format (since 0.1.8).
- A saved network made up to have a million trip patterns at one stop is read in
  0.2 s, where it took a minute and a half.
- A saved network whose turn restrictions do not agree with each other, or with
  the marks of the streets they start on, is refused by `verify` and by every
  function that reads it whole. One without the marks was read, and cars made
  the turns that are forbidden. Files that earlier versions wrote are read as
  before.
- `build_from_dir_cached()` in the core: of several `CacheParams::notes` with the
  same key the last counts, for the network and for whether the cache is valid.
  The same notes in another order were taken for the same, and the network
  read from the cache had the value of the first call.
- The first directions of a process, across Chile, with the car hierarchy:
  0.02 s instead of 0.9 when the system has the file in memory, 0.7 s
  instead of 1.0 when it has not, with 3 MB of memory and 105 MB of pages of the
  file instead of 1.1 GB. The file is 9 % larger than in format 3; for cars alone
  it is 20 % smaller. `bench/mapped-network/` has the numbers of Chile,
  Argentina and Brazil.

### Networks of whole countries built in less memory (all packages)

- Building the streets of Brazil takes 3.7 GB of memory instead of 12.1, and with
  the names and the car hierarchy, what an app that gives driving directions
  needs, about 7 GB instead of 12.8; the streets of Chile take 0.75 GB instead of
  2.2. It is also faster, up to twice as fast for the streets alone.
  `bench/country-build/` has the numbers of Chile, Argentina and Brazil.
- The `.pbf` file is read a piece at a time, twice, instead of being held in
  memory; what is not a file, such as a pipe, is read whole, and so are the
  bytes given to `build_from_bytes()`. A file must not change while a
  network is built from it.
- Networks, saved files and results are the same, whatever the number of
  threads.

### Damaged `.pbf` files (all packages)

- A `.pbf` file that is damaged, or made up to do harm, ends in an error that
  names the file and says what is wrong, or is read at a cost in proportion to
  its size. Small ones took gigabytes of memory, or time without end: roles,
  tags and members repeated without end, blocks that inflate without measure,
  restrictions along ways of thousands of nodes, park-and-rides whose outline
  runs along a street over and over, and streets across a part of the world by
  the thousand. The bounds are many times what the files of Helsinki, Porto
  Alegre, Chile and Brazil use.
- A node whose latitude or longitude is not on Earth, or that lacks one of them,
  is an error that names it, and so is an element without an id. They were taken
  to be elsewhere, or at 0.
- Of a node that a file has more than once, as extracts put one after the other
  do, only the last one counts, for its tags as for its place: a barrier, a
  traffic signal or a park-and-ride of an earlier one stayed, and a park-and-ride
  was linked once for each.
- Lists of a `.pbf` file that come in several parts, or value by value, as the
  format allows, are read whole; the last part stood for all.
- A turn restriction along more than 1,000 street segments is left out, as one
  that could be read in too many ways already was. The longest of those places
  has 67.
- Networks of any other file are the same, byte for byte.

### Turn restrictions on streets that are cut (all packages): car times change

- A turn restriction goes on meaning the same turn when one of its streets is
  cut. Transit stops, those that a scenario adds and park-and-rides cut the
  street segment they are on in two, and the restrictions stayed on the first
  half: beside a junction, a forbidden turn could be made and a mandatory one
  closed the street to cars. A park-and-ride on the street of a mandatory turn
  could also end the build with a panic.
- A restriction by a way (`via`) goes along all of it when other streets cut it in
  several segments. Only the last of these was kept, with the same effects. A
  relation whose ways do not go on from one another is left out (one in Chile,
  none in Porto Alegre or Helsinki).
- **Times by car change** on networks with turn restrictions, by car alone and in
  the access to and the egress from public transport, and mostly on those with
  GTFS feeds. On the city of Porto Alegre with its two feeds, 132 of
  1,354 restrictions had lost their turn; of 1,601,473 pairs of points, 348,618
  (22%) take a minute or more less, by up to 14, and 11,096 a minute or two
  more. Without feeds 57 had, and 865 pairs take a minute more. In
  Helsinki it was 21 of 845 with its feed, and 1.1% of the pairs take less. Times
  on foot, by bicycle and by public transport with them do not change, nor do
  those of networks without turn restrictions.
- **Saved networks**: the format is the same, but the turn restrictions in a
  file are those of the version that built it. A network with turn
  restrictions is to be built again to have these. The cache that an
  earlier version made with `build_network(cache = TRUE)` is not used.

### Points far from Greenwich and from the equator (all packages): times change there

- Points meet the streets by the rule of everywhere else also where the
  degrees of longitude are more than 214.7 times the cosine of the latitude:
  New Zealand but for the far north, most of Alaska, the north-west of Canada
  (Yukon, Yellowknife, the north of British Columbia), the east of Siberia
  (Yakutsk, Magadan, Kamchatka, Chukotka) and Norilsk, and the far north of
  Greenland. The numbers that held the longitudes had no room there, and
  points were put elsewhere along their street, often at a corner, or on
  another street. It was so for the points of every function but
  `match_trace()`, for transit stops and for park-and-rides.
- In a made-up town at the coordinates of Wellington, 330 of 400 points move by
  more than a metre, by up to 127; 20% of the walking times change by more than
  30 seconds (by up to 381), 6% of those by bicycle and 4% of those by car. It
  is much the same at those of Anchorage and Yakutsk.
- Everywhere else the places are the same, to the bit, and so is every result.
  A saved network from there with public transport or park-and-rides is to be
  built again, for its stops to be on their streets. A difference from r5r
  (`diff:linking-at-far-longitudes`).
- The 180th meridian is an edge of the map, and the guides now say so: the
  ways of OpenStreetMap end at it, a point meets only the streets of its own
  side and no trip by street goes across (as before). A street that a file
  made elsewhere draws across it in one piece goes round the world by its
  coordinates: no point meets it, and it is left out of the index that points
  are looked up in, where it could take hundreds of megabytes. OpenStreetMap
  has none.

### Directions closed to bicycles (all packages)

- `bicycle:forward` and `bicycle:backward` with a value that forbids (`no`,
  `use_sidepath`, `dismount` and the like) take the permission of bicycles
  away in their own direction and do nothing else, whatever the other tags of
  the way say. They made the street one-way for bicycles in the other
  direction: a one-way street with its own direction closed was opened against
  the traffic (about 480 ways of OpenStreetMap), and one with both directions
  closed stayed open forward (about 200).
- Bicycle times become longer near them, and accessibility by bicycle lower.
  In Helsinki one street changes: of 336,727 pairs of 600 points 1 takes a
  minute more, and with `max_lts = 4` 6 of 339,912. On the city of Porto
  Alegre and in the whole of Chile no street changes, nor does any of the
  reference outputs of the samples. Walking and driving do not change. A
  difference from r5r (`diff:bicycle-closed-directions`).
- **Saved networks** keep the permissions of the version that built them.

### Trips that start the way the car is going (Rust crate)

- `DrivingParams::bearings` gives the bearing of the car at each origin of
  `driving_directions()`, and so of `osrm_route()`, in degrees from north
  with a tolerance (`Bearing`, 90 degrees by default) and the accuracy of the
  point (`Bearing::accuracy`, a standard deviation of 10 metres by default).
  The bearing chooses the street: among those at most three times the accuracy
  (and 100 metres) farther than the nearest, the one that suits the distance
  and the bearing best, and the nearest when none agrees. So a car is put on
  its own side of an avenue and not on a street that crosses. It may be on a
  motorway, in a tunnel or on a covered way, where no other point is. The trip
  starts only along the direction of the street that agrees with the bearing at
  that place; when neither direction does, or both do, it starts along either,
  as without a bearing, and on a one-way street in the direction of the street.
  Turning back is a turn at the next junction. The times are the same with the
  car hierarchy and without it.
- `snap_to_street()` gives the place of a point on the streets a car may use,
  one-way or not, by the rule of the origin of the directions: where
  it is, the metres to it, the name and number of the street, its bearing
  there in the direction of the car, whether that of the car agrees with it,
  the OpenStreetMap way and the street edge.
- `DrivingParams::hierarchy_only` makes `driving_directions()` give an error
  where it would leave the car hierarchy for the search, whose tables grow
  with the network: for devices with little memory.
- The memory of one call of these and of `match_trace()` on the network of
  a country is in their documentation.
- Without these no result changes.

### Tolls, ferries and unpaved streets

- `BuildOptions::road_features` (`--road-features`; off by default) makes a
  network know which streets have a toll (`toll=yes`), which are unpaved, and
  the ferries that take cars (`route=ferry`), which become streets for cars
  alone. A ferry takes cars unless its tags refuse them or name only other
  users, and takes the time of its `duration` tag, or that of a speed by its
  length, as where the tag makes it slower than 0.4 km/h (minutes written as
  hours); no point is linked to one. As ferries are ways to go, every result of the
  mode CAR can change where there is one.
- A street is paved or not by its `surface`, or `tracktype` without one. One
  with neither is taken for unpaved by its class and by how many
  streets there are around it: always for `track` and `unclassified`; for
  `service`, `residential`, `living_street` and `tertiary` where there are few. It is a
  guess, and `BuildOptions::untagged_streets` (`UntaggedStreets`) replaces its
  table.
- `DrivingParams::avoid` and `ItineraryParams::avoid` (`--avoid
  toll,ferry,unpaved` of `peabiru directions` and `peabiru itineraries --mode
  CAR`) keep the trips off any of the three, as a ban and not as a cost. The streets
  of the two points may have them, and so may the way out of a place
  that has no other: the fastest to a part of the network large enough,
  which the documentation of `DrivingParams::avoid` defines. When there is no such
  trip as few as possible are given up, and the trip says which. In the
  directions, a destination on a one-way street meets the nearest street with
  two ways instead only when no trip gets to its own, whatever is given up. On a
  network built without `road_features` `avoid` is an error.
- On a network with `road_features` maneuvers and direct car itineraries have
  `toll_distance`, `ferry_distance`, `unpaved_distance` (metres) and
  `not_avoided`, as do the tables of the command line and
  `write_itineraries_csv_with()`, and the steps of `osrm_route()` have the
  `classes` of their intersection. `Network::has_road_features()` and the
  line `road features` of `peabiru info` tell such a network.
- With the car hierarchy, one hierarchy answers with any of the three
  avoided, and the times are those of the search to the second. Matrices,
  accessibility, isochrones and `match_trace()` avoid nothing. The network of
  Brazil with names and hierarchy takes 4.8 minutes to build instead of 4.1 and
  7.2 GB of memory instead of 6.5, and its file is 2 % larger.
- `BuildOptions::surface_speeds` (`SurfaceSpeeds`, `--surface-speeds`; off by
  default) slows cars down by the surface of the streets: the speed is
  multiplied by 0.9 on rough paving, 0.7 on cobblestones, 0.8 on compacted
  ground, 0.65 on gravel, 0.55 on earth and 0.35 on sand, mud and the like,
  and `smoothness` sets a highest speed. A street with several values of
  `surface` has the lowest factor of them. Streets taken for unpaved without a
  tag count as gravel. The values are this project's own choice, and can be replaced
  one by one (`--surface-speeds=gravel=0.7,earth=0.5`).
- R and Python: `build_network(road_features =, surface_speeds =)` and `avoid` in
  `driving_directions()` and `detailed_itineraries()`; JavaScript:
  `buildNetwork({ roadFeatures, surfaceSpeeds })` and the option `avoid`. The
  results have the four columns, those of the directions of `match_trace()` too,
  only on a network with road features. What was not avoided is one text,
  `"toll;ferry"`, empty when nothing was given up. In `detailed_itineraries()`
  `avoid` goes with the mode `CAR` alone; any other is an error.
- On a network with road features `street_edges()` (`streetEdges()` in
  JavaScript, `street_edge_attributes()` in the core, `peabiru street-edges`)
  has four more columns, after `length_m`: `surface`, by the `surface` tag or
  the `tracktype` of the street, one of the names `paved`, `rough_paved`,
  `cobble`, `compacted`, `gravel`, `earth` and `soft` of `surface_speeds`,
  missing where the tags do not say it; and `toll`, `ferry` and `unpaved`, which
  `avoid` goes by. A street taken for unpaved without a tag is `unpaved` with
  no `surface`. On any other network the table is as it was.
- Swift (`mobile/`): `avoid` in `RouteOptions`, a set of `RoadFeature`; the
  metres in `Route` and `Maneuver`, and `notAvoided` in `Route`;
  `hasRoadFeatures()`; and the error `NoRoadFeatures`.
- **Saved networks**: a network with `road_features` is saved in format 3
  (or 4, when it is to be used from its file) with one more section and a mark
  that says so. Without the option files are the same, byte for byte.
- Without these options no result, array or file changes.

### Arguments (Python and JavaScript)

- **Whole numbers**: one rule for every argument that is a count or a whole
  number (`time_window`, `percentiles`, `max_rides`, `max_lts`, `n_threads`, the
  limits in minutes, `seed`, `budget` and so on), the same in R, Python and
  JavaScript. A number within 1.5e-8 of a whole one is that whole number, whichever
  side it is on, and its bounds and repeats are those of the whole number; any
  other, such as 2.5, is an error that names the argument. `0.29 * 100`, which is
  28.999999999999996, was cut to 28 by some arguments of the Python package, and
  in JavaScript gave the results of `percentile` the name of a column that is not
  there. The `times`, `dwell`, `headway` and `pattern` of a transit scenario, which
  took exact whole numbers alone, follow the rule too. `percentile` of the location
  functions in Python goes from 1 to 99, as `percentiles` does.
- **One value**: an argument that is one value is an error, which names it, when
  it comes inside a list, a tuple, an array or a Series (an array or a typed
  array in JavaScript), also alone. `drop_geometry=[False]` was taken as true, and
  `[0]` and `["WALK"]` as 0 and "WALK" by some arguments and not by others. Arguments
  that take several values, such as `mode`, `percentiles` and `cutoffs`, take one in a
  list as before; `mode_egress` is one value. An array of numpy without
  dimensions is a value. In JavaScript `verbose` and `progress` of
  `detailedItineraries()` and `tripOptions()` are checked, as in the other functions.
- JavaScript: `newCarspeeds`, `newLts`, `travelTimes` and the tables of
  `allocateBudget()`, given as columns, are an error that names two columns when
  their lengths differ. The rows past the shorter one were left out, or taken for
  rows without a value.
- JavaScript: every function that takes a `signal` refuses one that is not an
  AbortSignal. `toBytes()` and others with an AbortController, on a network with
  workers, left a task behind whose answer ended the Node process. An `onWarning`
  that throws in `buildNetwork()` or `loadNetwork()` stops the workers of the network,
  which went on without one to free them by.

### Swift package for car navigation on iOS

- `mobile/` has a new crate, `peabiru-mobile`, and the Swift package `Peabiru`
  over it (UniFFI): a `Network` opened from a file that
  `peabiru build ... --save-network FILE --mappable` wrote, with
  `route(from:to:bearing:options:)`, `matchTrace(points:options:)`,
  `snap(point:bearing:)` and `verify(path:)`, as typed values and errors. The
  calls that take time are `async` and stop when their task is cancelled.
- The memory of every call is bounded whatever the size of the network: a route
  and the matching of a trace need the car hierarchy and are an error without
  it, and a trace has at most 10,000 points and 5,000 km.
- `mobile/build-ios.sh` builds the package, with an XCFramework for iOS, its
  simulator and macOS, and `mobile/ios-example` is an app that draws a route.
  Neither is published yet.

## 0.1.10

### Isochrones: a ring inscribed in another no longer stops the polygons (all packages)

- `isochrone()` stopped with "Found polygons without undefined
  interior/exterior relationship" when every vertex of one ring of a
  polygon lay on the ring around it, which travel times in whole minutes
  can produce where grid values equal a cutoff (seen by car from the centre
  of the Recife metropolitan region, at `zoom = 11` and 45 minutes). The
  middles of the ring's sides now say whether it is inside or outside.
  Isochrones that were returned before are unchanged.

### Bicycles ride the parts of the end streets only where they may (all packages)

- A trip by bicycle starts and ends on the part of a street segment
  between the point and the segment's ends. Those parts were ridden at the
  cycling speed at the origin whatever the street allows, and at the
  destination timed by the mode the search arrived with at the end of the
  segment, as in r5r. Each part is now timed as that direction of the
  segment lets a cyclist travel it, by the rule of the rest of the trip:
  ridden at `bike_speed` where cycling is allowed at `max_lts`, walked at
  `walk_speed` where it is not (a street above `max_lts`, or one that
  forbids cycling that way) and walking is allowed, ridden where neither
  is. Between two points on the same segment, a direction ridden goes
  straight along it as before; a direction walked is compared with the
  route round the segment's ends, and the faster is taken. The parts keep
  no slope cost. `max_lts` (`maxLts` in JavaScript, `--max-lts` on the
  command line, `RouteParams::max_lts` in the core) now applies to them.
- **Bicycle travel times change, and only become longer**: in
  `travel_time_matrix()`, `expanded_travel_time_matrix()`,
  `arrival_travel_time_matrix()`, `isochrone()` and `accessibility()`
  (lower) by bicycle, the direct trip by bicycle and the bicycle access to
  the stops with `mode = c("BICYCLE", "TRANSIT")`, in both street engines
  (search and hierarchy, which stay identical to each other) and with the
  levels of traffic stress of a `new_lts` scenario. A time is unchanged
  where neither point meets a segment walked in either direction, and
  always with `max_lts = 4`; otherwise it is longer by at most the walk of
  the walked parts less their ride. On r5r's Porto Alegre sample (1,227
  points, `max_lts = 2`), 504,259 of 1,452,296 pairs take longer (34.7%;
  median 1 minute, 90th percentile 4, up to 16) and 3,158 go beyond 120
  minutes; 8,898 leave 30 minutes and 12,284 leave 60. On its Sao Paulo
  sample (323 points), 40,302 of 104,329 (38.6%, up to 7 minutes). On the
  city of Porto Alegre (1,536 points of a 700 m grid), 171,847 of 417,988
  (41.1%; median 2, up to 45) and 11,850 go beyond 120 minutes. With a
  logistic decay at 30 minutes, bicycle accessibility falls by 3.1% in
  total on the Porto Alegre sample (1,218 of 1,227 points lower) and 2.7%
  on the Sao Paulo one. With public transport and a bicycle access
  (`max_bike_time = 20`), 1,467 of 61,440 pairs change on the city and
  15,146 of 60,800 on the Sao Paulo sample; both the direct bicycle trip
  and the access to the stops move.
- `detailed_itineraries()` and `trip_options()` time the parts the same
  way, so a direct bicycle trip takes the matrix's seconds: itinerary
  minus matrix, in minutes, was up to 25.9 on the city of Porto Alegre (279
  of 1,049 pairs over a minute) and is now 0 to 1 (the matrix rounds down)
  on every pair measured there and on both samples. An itinerary can
  therefore come out shorter than before where it used to take the slower
  end of the destination's segment (with `max_lts = 4`, 144 of 6,508 pairs
  of a grid on the city of Porto Alegre, by 0.1 to 2.3 minutes). A bicycle
  walked on a
  part stays a single `BICYCLE` leg, as walking in the middle of a
  bicycle trip already was. The bicycle legs from public transport to the
  destination (`mode_egress = "BICYCLE"`) do not change: the matrices time
  them from a table of distances that does not look at the level of
  traffic stress.
- What does not change: walking and driving (byte for byte), the
  linking of points to the streets, public transport without a bicycle
  access, the format of saved networks and the public API. Of the 26
  reference outputs of the samples, only the four by bicycle (the two
  matrices and the two accessibility tables) change. A deliberate
  difference from r5r (`diff:bicycle-end-parts`), checked by a relation:
  where neither point has a walked part, and with `max_lts = 4`, identical
  to r5r 2.5.0; elsewhere r5r's or later, by at most the extra seconds of
  the walked parts (`bench/compare/bicycle_relation.R`).

### Two points on the same street segment (all packages)

- When the origin and the destination meet the same street segment (the
  street between two intersections), the direct trip of
  `detailed_itineraries()` (alone, or as the direct trip among public
  transport itineraries) and the direct option of `trip_options()` now go
  straight along the segment when the mode may travel it in that direction
  and that is faster, as the travel-time matrices do. The search toward
  the destination reached the destination only from one of the segment's
  two ends, so the trip went to a corner and came back. On r5r's Porto
  Alegre sample, of 2,454 pairs of points 10 to 250 m apart, 414 walking
  itineraries change (by a median of 1.4 minutes, up to 15.9), 358 by
  bicycle (0.3, up to 4.4) and 729 by car (1.5, up to 5.8). **These
  itineraries change**: `segment_duration`, `total_duration`, `distance`,
  `total_distance`, the line (now the piece of the segment between where
  the two points meet it) and `osm_id_list` / `edge_id_list` (the
  segment's way and edge). On foot they now take the matrix's time to the
  second (they were 2.0 minutes slower than the matrix at the median and
  up to 16.6), and so do cars where the segment has the same speed both
  ways; a one-way street is driven in its direction only (car points link
  only to streets they may drive both ways). A bicycle rides along the
  segment where it may ride it (its permissions and `max_lts`) and is
  walked at the walking speed where it may not but walking is allowed, as
  the matrix now times it too (see the first section); where walking
  along is slower than riding round the segment's ends, the trip goes
  round, as the matrix does. The same point as origin and destination is a trip of no length
  along the street (only the walks off the street, there and back), where
  it went to a corner and back.
- What does not change: every other pair (byte for byte, on the samples
  of Porto Alegre and São Paulo in all three modes and with public
  transport), the legs to and from public transport, the travel-time
  matrices, isochrones and accessibility, and the format of saved networks.
  With `shortest_path` and public transport, the faster walk may now beat
  a public transport trip, and in `trip_options()` it may dominate public
  transport options it did not before (3 pairs of the sample).
- This is a difference from r5r, whose itineraries take the detour (see
  the comparison pages).

### Loads held to the capacity of the vehicles (all packages)

- `assign_demand(capacity_limit = TRUE)` (`capacityLimit: true` in
  JavaScript, `peabiru assign --capacity-limit` on the command line,
  `AssignParams::capacity_limit` in the core) makes the capacity a limit,
  with method `shortest`: a vehicle takes no more than its capacity. The
  trips are loaded as before, then the vehicles are followed in time
  order: at each departure from a stop those on board keep their places
  and the room left goes to those who reached the stop first (those who
  came at the same moment share it in proportion). Those left behind go on
  from that stop at that moment by the fastest trip the timetable then
  offers, never on a vehicle that refused them (a later vehicle of the
  line, another line, a walk), within `max_rides` and `max_trip_duration`;
  they do not foresee crowding. A trip of the timetable is one vehicle;
  the vehicles of a frequency period are counted one per headway from its
  start. Every boarding comes at least a minute after it is decided, so one
  pass is exact and the tables do not depend on the threads. `segments`,
  `stops`, `routes` and `trips` gain `denied_boardings` (the boardings
  refused; a traveller refused twice counts twice) and `denied_travellers`
  (the travellers refused there, each counted once however many vehicles
  refused it: at the boarding of the segment, at the stop, by the vehicles
  of the route and direction, by the trip or period at `from_stop_id`; at
  most `denied_boardings`; a traveller refused at two stops counts at both,
  and once in `pairs`), and `pairs` gains `denied`, `not_served` (part of
  `assigned`) and `extra_time` (mean minutes beyond the trip without the
  limit); the means of `pairs` are then those of the trips served. When
  nobody is refused the tables are those without the limit, the new
  columns at 0. It needs `capacity`, and is an error with
  `frequency_share` and in the parts of the JavaScript workers: with the
  limit `assignDemand()` runs on one worker. Without it nothing changes
  (the command line gives the same bytes as before on the samples of São
  Paulo and Porto Alegre, every table, both methods). On Porto Alegre (100
  points, 3,950 pairs, 99,374 trips in 30 minutes, vehicles of 80), where
  the loads without the limit reach 13.7 times the capacity of a vehicle,
  65% of the assigned trips are refused at least once and 36% cannot then
  arrive within the 70 minutes allowed; the trips served that were refused
  take a median of 4.6 more minutes (12.3 at the 90th percentile). With a
  tenth of the demand (loads up to 1.37 times the capacity), 0.8% are
  refused, 0.14% not served, and the extra time has a median of 0.6
  minutes. The call took about 5.5 s instead of 1.4 s with the full demand
  (about 1.5 s instead of 1.4 s with a tenth; network build of 0.85 s
  included) and 25% more memory.

### Car travel times count the turn onto the destination's street (all packages)

- **Travel times by car change.** The time by car to a point was the
  earliest time at either end of the point's street segment plus the part
  of the segment up to the point, at the speed of the segment's forward
  direction both ways, as r5r times it: the turn from the street the car
  arrives by onto the segment was left out. It is now counted (0, 10, 30 or
  90 seconds; a turn restriction that forbids it is kept), with the speed
  of the direction driven, as the car itineraries count them. This changes
  the travel-time matrices with `mode = "CAR"` (`travel_time_matrix()`,
  `expanded_travel_time_matrix()`, `arrival_travel_time_matrix()`,
  `pareto_frontier()` without fares), `accessibility()` and `isochrone()`
  by car, the direct trip by car with `mode = c("CAR", "TRANSIT")`, and the
  legs by car from public transport to the destination (`mode_egress =
  "CAR"`); the times to the stops of a car access do not change. A time is
  r5r's or longer by up to 90 seconds before the rounding to whole minutes,
  rarely shorter (where the direction driven is faster than the forward
  one). On r5r's Porto Alegre sample (1,227 points, 1,483,605 pairs),
  270,072 pairs take one minute more, 2 take two more and 5 one less; on
  its Sao Paulo sample (323 points), 19,893 of 104,329 pairs take one
  minute more and 135 two more. Car matrices are no longer r5r's in every
  pair: a deliberate difference (`diff:car-turn-at-destination`).
- A car itinerary now takes the matrix's seconds but for a second of
  rounding (on networks with turn restrictions too: see the next section). On r5r's Porto Alegre sample (60 origins to 1,227 points,
  73,008 pairs), itinerary minus matrix was 0.68 minutes at the median,
  1.13 at the 90th percentile and 1.82 at most; now 0.50, 0.90 and 1.00
  (the matrix rounds down to whole minutes).
- What does not change: walking and cycling times, everything by public
  transport without a car, the format of saved networks and the public
  API. Car matrices take longer: with the network built too, about 3% to
  6% (Porto Alegre: 1,227 x 1,227 points by contraction hierarchy 0.80 to
  0.85 s, by search 1.15 to 1.20 s; the city with its turn restrictions,
  1,600 x 1,600 points, 7.7 to 7.9 s, 4 threads); the matrix alone on a
  network already built, by contraction hierarchy, about 1.5 to 2 times
  as long (the same 1,227 x 1,227 points from Python: 0.16 to 0.31 s with
  one thread, 0.08 to 0.11 s with four), because the last step now keeps a
  time for each street segment of the destinations instead of each
  corner.

### The capacity of frequency-based trips in whole vehicles (all packages)

- **The `capacity` and `load_factor` of `assign_demand()` with method
  `shortest` change on networks with frequency-based trips
  (`frequencies.txt`)**, and so does the `max_load_factor` of `routes`
  (and the two stops where it is, when another pair of stops now has the
  largest). A period of a frequency-based trip counted `(last - first) /
  headway + 1` vehicles on a segment, `first` and `last` the earliest and
  latest expected boarding of its passengers there, a fractional number. It
  now counts whole vehicles, as the capacity as a limit does: the vehicles
  of a period are one per headway from its start, a passenger boarded at an
  expected time is on the vehicle of the headway its start falls in
  (boarding time less the time of the trip at the stop), and the period
  counts its vehicles from the first to the last with passengers on the
  segment, those in between included. A row of `trips` of a period changes
  by less than one vehicle either way; a segment adds up its periods. On
  the São Paulo sample (27 points, every pair, 14:00, 60 minutes, vehicles
  of 80), the capacity of 52 of 57 rows of `trips` changes (from 13.5% less
  to 20.4% more; the period of 14:00 of `2002-10` at `spo_gtfs:6714596`,
  516.44 before, is 480 now, 6 vehicles), that of all 27 segments (10% less
  to 7.1% more), load factors by up to 0.017, and the `max_load_factor` of
  the 7 routes by up to 0.017 (`2002-10`: 0.211 to 0.227). With and without
  `capacity_limit` the definition is now the same, so with the limit and
  nobody refused the tables are exactly those without it.
- What does not change: the loads, every column on networks of timetables
  (byte for byte on the Porto Alegre sample, every table), method
  `frequency_share` (whose capacity is the departures of the window, byte
  for byte on both samples), and the tables without `capacity`.

### Car travel times through turn restrictions (all packages)

- The car search of the travel-time matrices keeps, of the ways of
  reaching a street in the middle of the same turn restrictions (the same
  progress through them), the fastest; it kept the first to reach the
  street, whatever its time, as r5r does. Car travel times are now the
  fastest the network allows, and a car itinerary takes the matrix's
  seconds but for a second of rounding on every network. **Car travel
  times change on networks with turn restrictions, and only become
  shorter**: in `travel_time_matrix()`, `expanded_travel_time_matrix()`,
  `arrival_travel_time_matrix()`, `pareto_frontier()`, `accessibility()`
  and `isochrone()` by car, the direct trip by car with `mode = c("CAR",
  "TRANSIT")`, the legs by car from public transport to the destination
  (`mode_egress = "CAR"`), the times to the stops of a car access, and
  street scenarios with `new_carspeeds`. On the city of Porto Alegre (1,354
  turn restrictions, 1,536 points of a 700 m grid, 1,601,519 pairs), 12,943
  pairs take a minute less and none more. Car itinerary minus car matrix,
  in seconds, on 220 of those points (32,576 pairs not on one street
  segment): was -38 to 1 (1,253 pairs with the itinerary faster), now 0 or
  1 in every pair. r5r's Porto Alegre and Sao Paulo samples have no turn
  restrictions: nothing changes there (the 26 reference outputs of the
  samples are byte for byte the same). A deliberate difference from r5r
  (`diff:car-fastest-in-restrictions`): against r5r 2.5.0 on the city,
  7,814 pairs take one minute less, 1,335,104 the same, 256,735 one more,
  1,313 two more and 553 three to five more (a turn restriction that
  forbids the turn onto the destination's segment).
- What does not change: walking and cycling (byte for byte on the city
  and the samples), public transport without a car, the contraction
  hierarchy (used only for cars on networks without turn restrictions),
  the format of saved networks and the public API. The time of car
  matrices on the city stays the same within the noise (1,536 x 1,536
  points, 4 threads: median of 5 runs 7.6 s, 7.5 s before, on a loaded
  machine).

## 0.1.9

### Car itineraries take the fastest route (all packages)

- The trip by car alone of `detailed_itineraries()` (and the direct trip by
  car among public transport itineraries, with `mode = c("CAR",
  "TRANSIT")`) and the direct option by car of `trip_options()` now take
  the fastest route. Their search toward the destination estimated the
  time left at 8 km/h, far below the speed of the streets, and so was not
  exact: it returned slower, often longer routes than the fastest one, and
  slower than the travel-time matrix. **Car itineraries change**: their
  `segment_duration`, `total_duration`, `distance`, `total_distance`, line
  and `osm_id_list` / `edge_id_list` are those of the fastest route, which
  for most pairs is not the old one. They now agree with the travel-time
  matrices by car: the same time in seconds but for the turn from the last
  street onto the destination's street segment, which the itinerary counts
  and the matrix does not (up to 90 seconds). On r5r's Porto Alegre sample
  (95 points, 8,742 pairs), the car itinerary was slower than the matrix
  by a median of 4.5 minutes, 11.6 at the 90th percentile and up to 33.3;
  now by 0.7, 1.1 and 1.5 (the matrix gives whole minutes, rounded down).
  8,003 of the pairs are faster than before, by a median of 4.2 minutes
  (up to 32.6), and 683 keep their route. On the whole city of Porto
  Alegre (128 points), 13 pairs that the matrix reached within
  `max_trip_duration` had no car itinerary; now all have one. With
  `shortest_path` and public transport, a car trip may now be faster than
  the public transport trip that was chosen before. Inside turn
  restrictions the search compares two ways of reaching a street by their
  time, where the matrix keeps the first: in a few pairs the itinerary is
  slightly faster than the matrix.
- What does not change: walking and cycling itineraries (byte for byte),
  the legs by car to and from public transport (`mode_egress = "CAR"`,
  car access), the travel-time matrices, isochrones and accessibility,
  and the format of saved networks.
- The search is exact with an estimate that never overstates the time
  left: the straight line to the destination at the speed of the fastest
  car street of the network, or the car times to and from a few landmarks
  of the network, whichever is larger. Both are derived from the network
  on the first car itinerary and kept with it (a street scenario
  (`new_carspeeds`) has its own; about 60 ms and 2.3 MB for the 73,000
  vertices of Porto Alegre). Car itineraries take about 1.4 times as long
  as before on Porto Alegre (all pairs of 128 points: 11.8 s instead of 8.6
  on 4 threads); walking and cycling itineraries are about 1.7 times
  faster than before (an unrelated speed-up of the same search).
- This is a difference from r5r, whose car itineraries are the slower
  ones (see the comparison pages).

### Demand loaded on public transport (all packages)

- `assign_demand(by_trip = TRUE)` (`byTrip: true` in JavaScript,
  `peabiru assign --table trips` on the command line,
  `AssignParams::by_trip` in the core, whose result has the new
  `DemandAssignment::trips`) adds a fifth table, `trips`: the passengers
  of each trip between consecutive stops of its pattern (`pattern`,
  `route_id`, `direction_id`, `trip_id`, `frequency_start`,
  `stop_sequence`, `from_stop_id`, `to_stop_id`, `departure`, `load`),
  which join to the tables `trips`, `stop_times` and `frequencies` of
  `transit_patterns()`. A trip of the timetable is one vehicle; a
  frequency-based trip, boarded at expected times rather than on a given
  vehicle, has one row per period of `frequencies.txt`, all the vehicles
  of the period together. Summed over the trips the loads are those of
  `segments`, and the other four tables are the same with and without the
  table. Method `shortest` only: asking for it with `frequency_share` is
  an error.
- `assign_demand(capacity = )` (`capacity` in JavaScript, `peabiru assign
  --capacity N|FILE.csv` on the command line, `AssignParams::capacity`
  with `VehicleCapacity` and `CapacityRule` in the core) reports the load
  against the capacity of the vehicles: one number for every route, or a
  table by `route_id` (and `direction_id`) or `mode`. `segments` and
  `trips` gain `capacity` (vehicle capacity times the vehicles the load is
  spread over) and `load_factor`, `routes` gains `max_load_factor`,
  `max_load_factor_from_stop_id` and `max_load_factor_to_stop_id`; routes
  without a capacity have them missing. Where the demand goes does not
  change: a `load_factor` above 1 says where the travellers would not fit.
  Both methods. Without it the tables are as before. The format of the
  shares of the JavaScript workers is version 2.
- JavaScript: `assignDemand()` runs on the workers of a network, as the
  routing functions do: the origins with demand (with `frequency_share`,
  the destinations) are shared out among them, and one adds the shares up
  in the order a single worker would, so the tables are the same whatever
  the number of workers. `nThreads` now limits the workers it uses (it had
  no effect), and networks of scenarios are shared out too.

### Networks kept beside their data (core, Python, command line)

- `build_network(data_path, cache=True)` in Python, `--cache` on the
  commands that take a directory as NETWORK, and `build_from_dir_cached()`
  (with `CacheParams`, `CachedNetwork` and `NETWORK_CACHE_FILE`) in the
  core keep the network built from a directory in its file
  `peabiru.network` and read it from there on the next call, in a fraction
  of the time of a build (Porto Alegre, the whole city with its two feeds:
  0.05-0.08 s against 2.5 s, for a file of 65 MB). The
  cache is used only when it was written by the same version of peabiru
  from the same `.pbf`, GTFS feeds (in the order the directory lists them)
  and, with slope costs, `.tif` raster, compared by name, size and
  modification time, with the same build options; otherwise the network is
  built and the cache replaced. A cache that is cut short, damaged or of
  another version is never an error, nor a directory that cannot be
  written (a warning). The R package, the Python package and the
  command-line tool share the file. The format of saved networks does not
  change: what the cache was built from is kept in a note of the saved
  network, and files written by 0.1.8 still load.
- Python: with `cache=True`, `overwrite=True` builds the network and
  replaces a valid cache (without `cache` it still has no effect).

### Fares on frequency-based trips (all packages)

- With a fare structure, `travel_time_matrix()`, `accessibility()` and
  `pareto_frontier()` (`travelTimeMatrix()`, `accessibility()` and
  `paretoFrontier()` in JavaScript; `peabiru matrix`, `accessibility`,
  `pareto`, `locate` and `catchment` with `--fare-structure`;
  `TransitParams::fare_structure` in the core) now ride trips given by
  frequencies (GTFS `frequencies.txt`) in every period of the day. A state
  boards each trip of a pattern at its first vehicle after the board slack
  over all the trip's periods (the vehicles of a period placed by the
  draw's random offset, as without fares); before, a later period of a
  trip, and a later trip of the pattern, replaced the boarding found in an
  earlier one, so that those trips were ridden only in their last period
  of the day. **Results with fares on networks with frequency-based trips
  change**: on the São Paulo sample at 14:00 the matrix with fares was
  the walking matrix and now rides the subway and the buses; with fares
  that never bind, the travel times are those without fares up to the
  sampling of the departure times. Networks of timetables give the same
  results as before, byte for byte. This is a deliberate difference from
  r5r (see the comparison pages).
- Removed, since the trips are now ridden: the note added in 0.1.8 that
  said they were not, `fare_frequency_note()` in the core,
  `peabiru.FareFrequencyWarning` in Python (an exported name, gone after
  one release), the `onWarning` text in JavaScript and the `note:` line of
  the command-line tool.

### The walk off the street at both ends of a direct trip (all packages)

- A point away from the streets is reached on foot (at `walk_speed`,
  whatever the mode) from where it meets the nearest street. The
  travel-time matrices counted that walk at both ends of a trip; the
  trip by the street mode alone of `detailed_itineraries()` counted it at
  the origin only. It now counts both: its `segment_duration`,
  `total_duration`, `distance` and `total_distance` include the walk from
  the street to the destination, and its distance the walk from the
  origin to the street too, so that on foot an itinerary takes the
  matrix's time, within a second (the matrix gives whole minutes, rounded
  down). On the Porto Alegre sample, on a grid of 60 points of which half
  are 300 m to 1.5 km from the streets, 382 of the 1,104 pairs walked more
  than 2 minutes less in the itinerary than in the matrix (up to 24
  minutes); now 2 pairs do, both of points on the same street segment,
  which the itinerary leaves at an end and comes back to.
- Because the direct trip is now timed as public transport trips are
  (whose last leg counted the walk to the destination already), a public
  transport itinerary takes the ride where the direct trip was faster only
  because it left that walk out; `trip_options()` times its direct option
  the same way, and the trip limits count the walk.
- The first leg of a public transport trip counts the walk from the
  origin to the street in its `distance` too (its duration counted it
  already). The lines of the legs do not change: they run along the
  streets.
- The core: `ItineraryLeg::duration_s` and `distance`, and
  `Itinerary::total_duration_s` and `total_distance`, change accordingly;
  the command line's `itineraries` and `options` too.

## 0.1.8

### Demand loaded on public transport (all packages)

- New `assign_demand()` (`assignDemand()` in JavaScript, `peabiru assign`
  on the command line, `assign_demand()` with `AssignParams` in the core):
  a table of demand, trips between pairs of points in a period, is loaded
  on the public transport network. Four tables come back: `segments` (the
  passengers each trip pattern carries between consecutive stops, keyed by
  `pattern` and `stop_sequence` as the table `pattern_stops` of
  `transit_patterns()`), `stops` (boardings, alightings, transfers and
  first boardings), `routes` (boardings, passenger-kilometres,
  passenger-hours and the largest load of each route and direction, with
  the two stops of it) and `pairs` (per row of the demand, the trips
  assigned to public transport, made by the street mode alone and left
  without a trip within the limits, and the mean travel, waiting, walking
  and riding times and rides of the assigned).
- The default method, `shortest`, is all or nothing per departure minute: the
  trips of a pair are spread evenly over the departure minutes of the time
  window, and those of a minute all take the fastest trip of that minute,
  the one `expanded_travel_time_matrix()` reports. Vehicles have no
  capacity, travel times do not change with the loads, and the demand of a
  pair is not divided among lines that serve it about as well. On a
  network with frequency-based trips a vehicle is boarded after its
  expected wait, as in `trip_options()`: there are no random draws and no
  seed.
- The tables add up (the parts of each pair, first boardings against
  assigned trips, boardings against alightings, and the loads along each
  pattern) and do not depend on the number of threads: each origin is
  searched once for all its destinations, and the origins are added up in
  the order they were given.
- A second method, `frequency_share` (`--method frequency_share` on the
  command line, `AssignMethod::FrequencyShare` in the core), shares the
  demand among lines by frequency, with the same four tables and columns.
  The service of the time window is read as lines: each trip pattern with
  departures in the window, with a frequency (the trips that leave their
  first stop in the window over its length; a trip of `frequencies.txt`
  by the part of each period inside the window over its headway) and the
  mean times of those trips between stops. A traveller follows the
  strategy of least expected time (Spiess and Florian, 1989,
  doi:10.1016/0191-2615(89)90034-9): at each stop the first vehicle to
  come of the attractive lines is boarded, after 60 s and `wait_factor`
  (`waitFactor`, `--wait-factor`; 0.5 by default) times their combined
  headway, and the passengers at the stop are shared among those lines in
  proportion to their frequencies. Streets, walks between stops and
  limits are those of `shortest`; `max_rides` is honoured (at most 8) and
  `max_trip_duration` limits the expected time of a pair. All the trips
  of a pair are assigned, direct or unassigned together, and the times
  and rides of `pairs` are expected values. There is no capacity and no
  crowding. Each destination is worked out once for all its origins, and
  the tables do not depend on the number of threads.
- Any other `method`, a `wait_factor` other than 0.5 with `shortest`, an
  id of the demand that is not among the points, a pair that appears twice
  and trips that are negative or not finite are errors.
- The existing functions give the same results as before.
### Public transport scenarios (all packages)

- `apply_transit_scenario(network, modifications)` (`applyTransitScenario()`
  in JavaScript, `--transit-scenario FILE.json` on every command of the
  command line) gives a new network with the timetable changed, which
  every function takes like any other network; the network it came from
  stays as it was. The two share the streets, the stops and the walking
  tables in memory, and only the trips of the patterns that change are
  copied: applying a scenario takes microseconds to milliseconds. Three
  kinds of modification, applied in order, each on the trips of one or
  several `route_id`s, optionally narrowed by `direction_id`, `pattern`,
  `trip_id` and a time of day from `start` to `end`:
  - `scale_frequency(factor)`: the headways of frequency-based trips are
    divided by the factor (an entry partly inside the period is split);
    scheduled trips are multiplied in number, group by group (a pattern
    and a service), the first and last departure kept and the others
    spread along the old ones, each with the running times of the nearest
    old trip;
  - `remove_trips()`: the trips, or the part of the frequency periods
    inside the period, are taken out;
  - `adjust_speed(factor, from_stop_id, to_stop_id)`: running times are
    divided by the factor, on the whole trip or between two stops, dwell
    times kept.
  A modification that selects no trip is an error that names it and the
  step at which the selection became empty.
- In Python and R the modifications are made by `scale_frequency()`,
  `remove_trips()` and `adjust_speed()`; in JavaScript they are plain
  objects (`{ type: "scale_frequency", routeId: "T9", factor: 2 }`); on the
  command line, a JSON list of objects with the keys of the Python
  arguments.
- JavaScript also takes the keys as that JSON file spells them (`route_id`,
  `direction_id`, `trip_id`, `from_stop_id`, `to_stop_id`), so a scenario
  file of the command line, read with `JSON.parse`, goes to
  `applyTransitScenario()` as it is; the two spellings of a key in one
  object are an error.
- `transit_scenario_summary(network)` (`transitScenarioSummary()`, `peabiru
  scenario`): one row per modification, with the patterns touched and the
  scheduled trips and frequency departures before and after.
- New stops, new routes and trips sent another way, as three more kinds
  of modification of the same scenarios (`add_stops()`, `add_route()` and
  `reroute()` in R and Python; objects of type `add_stops`, `add_route`
  and `reroute` in JavaScript and in the JSON file of the command line):
  - `add_stops(stops)`: stops with a `stop_id`, a place and maybe a name,
    linked to the streets as the stops of a feed are when a network is
    built, after the stops the network has; the transfers and the walking
    tables around them are those of a build. A stop that cannot be linked
    is an error that names it. The scenario network has its own copy of
    the streets (hierarchies and other caches are its own too), so this
    kind takes longer and more memory than the others; networks built
    with elevation refuse it.
  - `add_route(route_id, stops, headways, speed | times)`: one pattern of
    a new route, as a frequency-based trip (`exact_times = 0`) with a
    headway for each period of the day, on an existing service or, by
    default, every day of the calendar of the network. The times between
    stops are given, or come from a speed along the shortest way on the
    streets cars may use, which is also the line the route is drawn
    along. Optional short name, mode (bus by default), `direction_id` and
    dwell; the way back is a second `add_route()` with the same
    `route_id` and the other `direction_id`.
  - `reroute(route_id, from_stop_id, to_stop_id, via, speed | times)`:
    the selected trips go from one stop to the other by the stops of
    `via` (none: the stops in between are skipped), on a new pattern;
    times before the stretch are kept and those after it shifted. Trips
    outside the selection keep the old way, and a frequency-based trip
    partly inside the period is split in two (`<trip_id>:r1`).
  The summary of a scenario has one more column, `stops_added`. A
  scenario with new routes or other ways finds the transfers between
  stops again; one without new stops still shares the streets and the
  walking distances with the network it came from.
- A scenario network is saved and loaded like any other and keeps its
  summary. The saved format has one more section for it: files written by
  earlier development versions are refused (the format version is still
  1, as no release has written it).
- In the core: `apply_transit_scenario()`, `transit_scenario_summary()`,
  `TransitModification`, `TransitChange`, `TransitScenarioSummary`,
  `NewStop`, `HeadwayPeriod`, `StretchTimes`. A
  `Network` now holds its streets and the tables of its public transport
  by reference count.

### Itineraries on frequency-based feeds (all packages)

- `detailed_itineraries()` (`detailedItineraries()` in JavaScript, `peabiru
  itineraries` on the command line) routes public transport on a network
  whose GTFS has frequency-based trips (`frequencies.txt`), which used to
  be an error. Such trips have no timetabled departure, so the itineraries
  have expected waits and no random draws, by the search of
  `trip_options()`: a vehicle is boarded a minute (the minimum time to
  board) plus half the headway after the traveller reaches the stop,
  within the period; where `exact_times` is 1, at its scheduled
  departures. The itinerary is the fastest option of `trip_options()` on
  total time over the departure window; with `shortest_path = false`, the
  trip by the street mode alone and the fastest trip of each departure
  minute (with fares, the trips no other beats on time and fare), one per
  sequence of routes. The result is the same on every call.
- The result of such a call has one more column, `expected_wait`, after
  `wait` (`true`/`false` in the CSV files): whether the ride was boarded
  at an expected time. With `ride_details`, the `trip_id` of such a ride
  is the trip of `frequencies.txt` that gives its times. The call says
  once that the waits are expected ones: a warning of the new class
  `ExpectedWaitWarning` in Python, a warning (`onWarning`) in JavaScript,
  a note on standard error on the command line (`--quiet` silences it).
- `suboptimal_minutes` above 0 is an error on such a network (trips slower
  than the best of their minute are not kept). Every other argument works
  as on a network of timetables. Networks without frequency-based trips
  give the same itineraries as before, and street itineraries are the same
  on any network.
- In the core: `ItineraryLeg::expected_wait`,
  `ItineraryNotes::expected_waits` and `expected_wait_note()`, and
  `ItineraryColumns::expected_wait` for the CSV files.
- `trip_options()`: periods of frequency-based trips with `exact_times = 1`
  are now scheduled departures in full: `start_time`, `start_time +
  headway_secs`, ... strictly before `end_time` (a departure at `end_time`
  itself used to be boarded), each boarded like a scheduled trip (at
  least a minute after the traveller is ready and strictly after that
  moment, where a departure at that very second used to be boarded).

### Saving a network (all packages)

- A built network can be kept and read back in a fraction of the time of
  building it, with the same results in every function: `save_network()`
  and `load_network()` in Python (a `Network` can also be pickled, and so
  be sent to the workers of a `multiprocessing` pool), `network.toBytes()`
  and `loadNetwork(bytes, { nThreads, useWorkers })` in JavaScript, and
  `Network::save`, `Network::load`, `Network::to_bytes` and
  `Network::from_bytes` in the core. On the command line,
  `--save-network FILE` writes the network of any command, and the file
  is then given where a directory is (`peabiru build DIR --save-network
  city.network`, `peabiru matrix city.network ...`).
- The file is in a binary format of peabiru's own (version 1), the same
  in every package and on every platform. It holds the streets, the
  public transport and the walking tables between the stops; contraction
  hierarchies and the grid links of isochrones are not saved, and are
  made again when first needed.
- Reading checks the signature, the format version, the length, a
  checksum and every table: a file that is not a saved network, is
  incomplete or damaged, or is of another version of the format, is an
  error that says so. The format may change between releases; a network
  is then built again from its `.pbf` and GTFS files.
- Saving writes a temporary file beside the target and renames it when
  complete: a save that fails or is interrupted leaves no incomplete
  file under the name asked for, and a file that was there is kept.
- In the core, `Network::note` and `Network::set_note` keep short texts
  with a network, which are saved with it.

### Command line

- `peabiru distance`: the pairs of points at most `--max-distance` metres
  apart in a straight line (`distance_matrix()` of the packages), with no
  network.
- `peabiru allocate`: a budget of facilities shared among groups
  (`allocate_budget()`), from a table of curves (`--curves`: `group`,
  `marginal`, optionally `order`) and a table of groups (`--groups`:
  `group`, `total`, optionally `covered`), with `--criterion`,
  `--weights`, `--tiers` and `--eligible`; `--table steps|groups`.
- `peabiru locate` and `peabiru catchment` take `--travel-times FILE.csv`
  instead of a network: `from_id`, `to_id` and `travel_time_pXX`,
  `travel_time` or `distance`, as `peabiru matrix` and `peabiru distance`
  write them and as the packages' `travel_times`. The points then need
  only their `id`; the network and the routing options are refused with
  it.
- `--capacity` of `peabiru locate` also takes the name of a column of the
  candidates (and of the existing facilities) with the capacity at each
  site.

### Itineraries and timetables (all packages)

- `transit_patterns()` (`transitPatterns()` in JavaScript, `peabiru
  patterns` on the command line): the trip patterns of a network, the stops
  of each (with the distance along the line of its rides), its trips and,
  when asked, the time of every trip at every stop, as tables.
- `detailed_itineraries()` and `trip_options()` take `ride_details`
  (`rideDetails`, `--ride-details`): the trip, pattern, direction and stops
  of each ride (`trip_id`, `pattern`, `direction_id`, `board_stop_id`,
  `alight_stop_id`, `board_stop_sequence`, `alight_stop_sequence`), with or
  without geometry and in the files of `output_dir`. Joined to the tables
  of `transit_patterns()` they give the stops a ride passes and the time at
  each. Results without the option are unchanged.
- `transit_patterns()` has a table `frequencies` (`--table frequencies`):
  the periods of the trips of `frequencies.txt`, with `trip_id`, `pattern`,
  `start`, `end`, `headway` and `exact_times`.
- `transit_supply()` (`transitSupply()`, `peabiru supply`): what the
  timetable offers on a date per route and direction (or route, or trip
  pattern) and time band: trips, first and last departure, mean and
  largest headway, median and 10th and 90th percentiles of the running
  time, length and speed of the line, vehicle-hours and
  vehicle-kilometres, and a planning estimate of the cycle time and of the
  vehicles that keep the headway (`cycle_time`, `vehicles`,
  `cycle_assumed`). Frequency trips count as their departures.
- `transit_vehicles()` (`transitVehicles()`, `peabiru vehicles`): the
  vehicles that run the trips of a date. A block of the feed (`block_id`)
  is a vehicle; the other trips of a route are chained at the stops where
  they end and start (or within `terminal_radius`), which gives the fewest
  vehicles without empty runs. Tables `blocks`, `in_service` and
  `summary`.
- In the core: `transit_supply` with `SupplyParams`, `SupplyBy` and
  `TransitSupply`; `transit_vehicles` with `VehiclesParams` and
  `TransitVehicles` (`VehicleBlocks`, `VehiclesInService`,
  `VehiclesSummary`); `PatternFrequencies`, the fifth table of
  `TransitPatterns`. The `block_id` of `trips.txt` is read and saved with
  the network.
- In the core: `transit_patterns`, `TransitPatterns` and its four tables;
  every ride of an `ItineraryLeg` has its stop ids (before, only with
  `osm_link_ids`), `trip_id`, `pattern`, `direction_id` and the positions
  of its stops in the pattern; `ItineraryColumns` with
  `write_itineraries_csv_with` and `write_trip_options_csv_with` choose the
  optional columns of the files. `direction_id` is read from `trips.txt`.

### Notes about what a result leaves out (all packages)

- Fares and frequency-based trips. With a fare structure,
  `travel_time_matrix()`, `accessibility()` and `pareto_frontier()` (and
  `peabiru matrix`, `accessibility`, `pareto`, `locate` and `catchment`)
  board a trip of `frequencies.txt` only in the last period it has in the
  day: earlier in the day those trips are not ridden, and the travel times
  are those of the timetabled trips, or of the street mode alone where no
  timetabled trip runs (as on the São Paulo sample, where the times with
  fares are the walking times). This was so and was not said; now a note
  says it once per call, when a fare structure is given, public transport
  is asked for and frequency-based trips of the modes run on the date: a
  message of class `peabiru_fare_frequency` in R,
  `peabiru.FareFrequencyWarning` (a `UserWarning`) in Python, `onWarning`
  in JavaScript (once, whatever the workers), a `note:` line on standard
  error on the command line (not with `--quiet`). The results do not
  change. `detailed_itineraries()` and `trip_options()` ride those trips
  with fares, at their expected times, and have no such note.
- `transit_supply()` by route and direction (the default) says how many
  routes of the result have trips without GTFS `direction_id`: their rows
  hold both directions together, so `headway_mean` and `headway_max` are
  about half and `vehicles` about twice those of one direction. A message
  of class `peabiru_supply_direction` in R,
  `peabiru.SupplyDirectionWarning` in Python, `onWarning` in JavaScript
  (`transitSupply()` now takes it), a `note:` line of `peabiru supply`.
  Rows by pattern (`by = "pattern"`) and `transit_vehicles()` tell the
  directions apart. The table does not change.
- In the core: `fare_frequency_note()`,
  `TransitSupply::routes_without_direction` and
  `TransitSupply::direction_note()`.

## 0.1.7

### Facility location (all packages)

- `allocate_budget()` (`allocateBudget()` in JavaScript) takes three
  columns of `groups`, named in `weights`, `tiers` and `eligible`: a weight
  per group (the utilitarian criterion multiplies the gains by it and
  stays exact for the weighted sum; maximin divides the share covered by
  it), a priority tier per group (the lowest first; within the tier the
  criterion decides) and whether the group may receive facilities at all.
  The result is never weighted and takes in every group, so runs with and
  without the columns can be compared.
- The `groups` table of the result has `priority`: the order in which the
  groups get their first facility.
- In the core: `allocate_budget_with` and `BudgetRules`;
  `BudgetAllocation::priority`. `allocate_budget` is unchanged.

## 0.1.6

### Facility location (all packages)

- Capacitated maximal covering (Current and Storbeck, 1988): `capacity` (a
  number or a column of the sites; `--capacity` on the command line;
  `LocationParams::capacity` in the core) limits the demand one facility
  serves. A candidate may then open more than once, `n_facilities` counts
  facilities, demand is served from the nearest points first and may be
  served in part (`served`, per demand point), and the existing facilities
  serve first. The result has who serves whom (`flows`; `--table flows`).
- `distance_matrix()` (Python; `distanceMatrix()` in JavaScript;
  `distance_pairs` in the core): the pairs of two sets of points at most so
  many metres apart in a straight line, with no network, as a table the
  location functions take (they now read a `distance` column too).
- `allocate_budget()` (Python; `allocateBudget()` in JavaScript; the core's
  `allocate_budget`): shares a budget of facilities among groups from the
  curve of each, where each facility adds most (the most demand covered
  for every budget; Fox, 1966) or to the group with the lowest share
  covered (maximin), so that the two can be compared (the price of
  fairness; Bertsimas, Farias and Trichakis, 2011).
- Maximal covering reports an upper bound (`upper_bound` in the summary;
  `LocationSolution::upper_bound` in the core): no choice of `n_facilities`
  sites covers more demand, so `covered / upper_bound` is a floor on the
  share of the optimum that the heuristic solution reaches.
- Partial set covering: `coverage` (`--coverage` on the command line;
  `LocationParams::coverage` in the core) makes `set_cover` find the fewest
  sites that cover a share of the demand, chosen by the demand each newly
  covers. The default, 1, is the model as before.
- The guides show how to get the coverage for every number of facilities in
  one call (`swap` off: the greedy sites are nested) and say that the table
  may hold any cost, such as a distance, in place of minutes.

## 0.1.5

### Facility location (all packages)

- `locate_facilities()` (Python, R; `locateFacilities()` in JavaScript; the
  core's `locate_facilities`; `peabiru locate` on the command line): where
  to open new facilities among candidate sites, by maximal covering (Church
  and ReVelle, 1974), location set covering (Toregas et al., 1971), p-median
  or p-center (Hakimi, 1964), on the travel times from the demand points to
  the sites by any mode. Existing facilities count first. Solved by
  heuristics, with no solver and no new dependency: a greedy construction
  (for maximal covering, at least 1 - 1/e of the best coverage; Nemhauser,
  Wolsey and Fisher, 1978) followed by vertex substitution (Teitz and Bart,
  1968), deterministic and independent of the number of threads. The result
  has the new sites with what each adds, the potential of every candidate,
  the facility and travel time of every demand point, and the objective
  before, after the greedy step and in the end.
- `floating_catchment()` (`floatingCatchment()`, the core's
  `floating_catchment`, `peabiru catchment`): the two-step floating
  catchment area (Luo and Wang, 2003), supply per unit of demand at each
  demand point, and its enhanced form (Luo and Qi, 2009) with any of the
  decay functions of `accessibility()`.
- Both take a table of travel times in place of a network (the packages;
  the core's `CostTable` is built from pairs, from a full matrix or from the
  minutes of a matrix of the crate).
- These functions are peabiru's own. A guide page in each site, "Facility
  location", works an example on the Sao Paulo sample.

## 0.1.2

The crates, the Python package and the JavaScript package, all with the same
number again (0.1.1 was a version of the JavaScript package only). A release
of metadata and documentation: the code is that of 0.1.0. The R package
stays at 0.1.0.

- Credits: the descriptions, the READMEs and the documentation now state
  up front that peabiru is a Rust port of Conveyal's R5 routing engine with an
  interface modelled on r5r (Ipea), from whose Java code the fare calculator
  and parts of the trip planner are translated; `CITATION.cff` lists R5 and
  r5r as references; and the documentation says that peabiru is not
  affiliated with or endorsed by Conveyal, Ipea or the r5r team. No change in
  the code.

## JavaScript package 0.1.1

- The npm package 0.1.0 was uploaded with a WebAssembly module built before
  the version was set: it routes as 0.1.0 does, but `coreVersion()` gave
  `"0.0.1"`. 0.1.1 is the same package with the module of the 0.1.0 core
  (`coreVersion()` is `"0.1.0"`, `version` is `"0.1.1"`). Nothing else
  changed, and the other packages stay at 0.1.0.

## 0.1.0

The R, Python and JavaScript packages have the same routing and network
functions. peabiru is described in its own terms: each package has one page
comparing it with r5r, and the comparisons that check the results live in
the repository (`bench/compare`), outside the packages.

### Routing and inputs (all packages)

- `trip_options()` (Python, R; `tripOptions()` in JavaScript; the core's
  `trip_options` and `write_trip_options_csv`; `peabiru options` on the
  command line): a multi-criteria trip planner. The trips not dominated on total time, fare, transfers and
  time on foot at each departure minute, merged into options, with their
  legs; frequency-based routes at their expected times. GTFS `exact_times`
  is now read (only this function uses it).
- Public transport by any subset of modes (`BUS`, `RAIL`, ...); bicycle and
  car access and egress, with `max_bike_time` and `max_car_time`.
- Detailed itineraries: the fastest trip or McRAPTOR alternatives
  (`shortest_path`, `suboptimal_minutes`), `all_to_all`, `drop_geometry`,
  `osm_link_ids`, scenarios and fares; CSV output in R and Python.
- Fares: fare structures (setup, read, write), `fare_structure` and
  `max_fare` in matrices, accessibility and itineraries (McRAPTOR), and the
  Pareto frontier of travel time and fare.
- Scenarios: car speeds by way or by polygon, `carspeed_scale`, levels of
  traffic stress by way or by line.
- Elevation: Tobler and Minetti slope costs from a GeoTIFF, in EPSG:4326 or
  SIRGAS 2000, SAD69, Corrego Alegre and their UTM zones, SIRGAS 2000 /
  Brazil Polyconic, WGS 84 / UTM and Pseudo-Mercator; voids and values beyond
  +/-3276.7 m wrap around as in R5, with a warning; where the pixel R5 reads
  depends on the machine, Java's `StrictMath` decides, with a warning.
- Network inspection: snapping, the bounding box, the street and transit
  networks as geometries, the dates with service, and the GTFS errors.
- GTFS is read as gtfs-lib reads it (including GTFS-Flex
  `locations.geojson`), and feeds with errors of priority HIGH are refused.
- Isochrone rings follow libstdc++'s order on Linux and Windows, and
  libc++'s on macOS. Park-and-ride areas link to the street as in R5; edge lengths use
  Apache Commons Math's `FastMath`.
- Argument errors name the argument, what was expected and what was given,
  in the same words in the three packages.
- Itineraries: rides along GTFS shapes whose stop times and points carry
  `shape_dist_traveled` are cut by those distances, as R5 cuts them (they
  were refused). With car egress through a turn restriction with two or
  more via ways, every pair gets the result of a freshly built network
  for that pair alone, with one warning per call naming the pairs whose
  result in R5 depends on the searches that ran before (they were
  refused).
- `write_fare_structure()` deflates the archive.
- "is not supported by peabiru yet" is now "is not supported by peabiru".

### Rust crate and CLI

- **Breaking:** `build_from_dir`, `build_from_bytes`,
  `build_from_bytes_with_elevation` and `build_network` return a `Network`
  (the street network and, with GTFS feeds, the transit layer linked to
  it), and every routing and inspection function takes `&Network` in place
  of the street network, transit layer and `TransitData` it took apart
  (`TransitData` is no longer public). `Network::street()`,
  `Network::transit()` (`None` without feeds) and
  `Network::build_warnings()` (the feeds built from with
  `ignore_gtfs_errors`, then the elevation raster's warnings) describe it.
  Public transport functions return `RouteError::Invalid` on a network
  without it. `pareto_frontier` routes by the access mode alone when
  `TransitParams::transit_modes` is empty; `setup_fare_structure`,
  `FareStructure::validate_for` and `WebMercatorGrid::for_network` take the
  network too.
- **Breaking:** `RouteError` no longer converts from `String` or `&str`;
  build `RouteError::Invalid` explicitly.
- **Breaking:** one name per concept in the parameter structs, the R and
  Python packages' argument name, with the unit in the field's
  documentation: `RouteParams::max_trip_duration_min` is
  `max_trip_duration` (minutes), as in `TransitParams`, `ItineraryParams`
  and `TripOptionsParams`; `walk_speed_kmh` and `bike_speed_kmh` are
  `walk_speed` and `bike_speed` (km/h) in all four;
  `TripOptionsParams::walk_resolution_s` is `walk_resolution` (seconds);
  `TransitParams::access_mode` is `mode`, as in `ItineraryParams` and
  `TripOptionsParams`. The engine's error messages use the new names.
- **Breaking:** `Criterion` is `#[non_exhaustive]` (the criteria of
  `trip_options` may grow), and `Criterion::ALL` and `TransitMode::ALL`
  are `&'static [_]` slices instead of arrays of a fixed length, so that a
  new criterion or mode does not change their type.
- `StreetVertices`, `StreetEdges`, `TransitStops` and `TransitRoutes`
  implement `PartialEq`, as the other result types do (not `Eq`: each holds
  coordinates as floats).
- `cargo test` passes in the packaged `peabiru-core`: the 38 tests that
  read the repository's sample data (`r/inst/extdata/spo`), which the
  crate does not carry, say on stderr that they are skipped and return.
- `output_dir` (R, Python, the CLI's `--output-dir`; the core's
  `CsvOutput::new`, now fallible, `write_itineraries_csv` and
  `write_trip_options_csv`): an id that cannot name a file in the
  directory (a path separator `/` or `\`, NUL; on Windows also
  `< > : " | ? *` or a control character) is an error naming it, before
  anything is routed or written. `trip_options()` uses the same rule.
- **Breaking:** renamed in `peabiru-core`: `r5r_trip_limits` is
  `accessibility_trip_limits`; `Elevation::r5r_name` and `from_r5r_name`
  are `name` and `from_name`; `FeedReport::r5r_refusals`, `r5r_warning` and
  `r5r_warnings_per_case` are `high_priority_cases`, `warning` and
  `warnings_per_case`; `TransitLayer::r5r_warnings` is `feed_warnings`.
- A snapshot of the public API (`tools/public-api/peabiru-core.txt`),
  checked in CI, so that changes to it are deliberate.
- **The command-line tool, redesigned** to be published as the crate
  `peabiru-cli` (binary `peabiru`): one command per function of the
  packages (`info`/`build`, `matrix`, `expanded`, `arrival`,
  `accessibility`, `isochrone`, `itineraries`, `pareto`, `options`,
  `snap`, `network`, `fares setup|read|write`, `completions`), named
  options with the packages' argument names in kebab-case, defaults and
  checks (`--departure 2019-05-13T14:00`, `--mode WALK,BUS`,
  `--max-walk-time Inf`, `--fare-structure fares.zip`, `--elevation`,
  `--new-carspeeds`, `--walk-resolution`, ...), networks as directories or
  a `.pbf` with `--gtfs` and `--tif`, CSV and GeoJSON output, `--output-dir`
  (one file per origin), help with examples for every command, exit status 0/1/2 and
  130 on Ctrl-C. What the environment variables switched
  (`PEABIRU_ELEVATION`, `PEABIRU_IGNORE_GTFS_ERRORS`, `PEABIRU_SCENARIO`,
  `PEABIRU_STREET_MATRIX`) is now an option (`--elevation`,
  `--ignore-gtfs-errors`, `--new-carspeeds`/`--new-lts`,
  `--street-engine`). Every command gives the R package's values
  (`bench/compare/cli_parity.R`). The old positional spellings
  (`ttm`, `transit`, `dump-edges`, ...) still run for the repository's
  scripts, undocumented, also as `peabiru dev <command>`.
- API: `find_snap`, `StreetNetwork::bbox`, `street_vertices`,
  `transit_stops`, `transit_routes`, `transit_service_dates`, `gtfs_errors`,
  `detailed_itineraries`, `write_itineraries_csv`, `Scenario` and its parts,
  `FareStructure` with `setup_`/`read_`/`write_fare_structure`,
  `pareto_frontier`, `Elevation` and `build_from_bytes_with_elevation`;
  `BuildOptions::ignore_gtfs_errors` and `BuildOptions::elevation`;
  `detailed_itineraries_noted` and `ItineraryNotes` (the pairs to warn
  about, and the pairs planned again with McRAPTOR because FastRaptor's
  path could not be read back). The CLI's `itineraries` reports
  those pairs on stderr, and `PEABIRU_FAIL_FAST_RAPTOR=1` fails every
  FastRaptor trip, to test the fallback.
- CLI: `isochrone`, `itineraries`, `dump-elevation`, `sample-raster`,
  `crs-transform`; `dump-edges` accepts a directory; `PEABIRU_ELEVATION`,
  `PEABIRU_IGNORE_GTFS_ERRORS`, `PEABIRU_SCENARIO`.
- Guide: pages and examples on itineraries, fares, elevation, scenarios and
  inspecting a network.

### Python

- New functions: `isochrone()`, `detailed_itineraries()`,
  `setup_fare_structure()`, `read_fare_structure()`, `write_fare_structure()`,
  `pareto_frontier()`, `find_snap()`, `street_network_bbox()`,
  `street_network_to_sf()`, `transit_network_to_sf()`,
  `check_transit_availability()`, `get_gtfs_errors()`.
- `output_dir` in the matrix and accessibility functions: one CSV file per
  origin.
- `n_threads` defaults to `math.inf`, all cores (`None` still means the
  same).
- The text columns of fare-structure tables have `object` dtype, as in every
  other result.
- Argument errors have the R package's messages in Python's terms
  (`peabiru._checkmate`): 1,367 cases shared with the R and JavaScript
  packages are checked (`bench/compare/argument_errors.json`). A list of one value counts as
  that value, as a vector of one in R. As in R: a missing destination id is
  an error; `isochrone()` with no origins is an error; `write_fare_structure()`
  checks the structure; the engine's refusals are `UnsupportedError`s.
- Ctrl-C tests bound the CPU time of the interrupted call, not the wall
  time, so a loaded machine no longer fails them.
- Docs: guides on itineraries, fares, elevation, scenarios, network
  inspection and GTFS errors; every function's docstring has a doctested
  example; one page compares the package with r5r and r5py.

### JavaScript

- **Breaking:** `network.buildWarnings()` gives the warnings of the build
  (elevation voids, samples on a pixel boundary, ...); it replaces
  `network.r5rWarnings()`, which is removed.
- New functions: `detailedItineraries()`, `setupFareStructure()`,
  `readFareStructure()`, `writeFareStructure()`, `paretoFrontier()`,
  `findSnap()`, `streetNetworkBbox()`, `streetNetworkToSf()`,
  `transitNetworkToSf()`, `checkTransitAvailability()`, `getGtfsErrors()`;
  `tif` and `elevation` in `buildNetwork()`.
- Argument errors have the R package's messages in JavaScript's terms, with
  the options in camelCase (engine errors too), checked on the 1,367 cases
  shared with the R and Python packages; every function refuses options it
  does not have (`detailedItineraries()` took `drawsPerMinute` and `seed`
  and ignored them). As in R: a missing destination id is an error;
  `isochrone()` with no origins is an error; the engine's refusals are
  `UnsupportedError`s.
- Fixed: `paretoFrontier()` defaults to `mode: ["WALK", "TRANSIT"]`;
  `getGtfsErrors()` copes with very long lists of errors.
- Guide: pages on itineraries, elevation, scenarios, inspecting a network
  and GTFS errors, and one comparing the package with r5r; a complete API reference
  whose examples are run and checked.

## 0.0.1

First release: networks from OpenStreetMap and GTFS, travel-time matrices,
accessibility, expanded and arrival matrices, and isochrones, on crates.io,
PyPI and npm.
