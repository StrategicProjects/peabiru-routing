# Scenarios: car speeds and traffic stress

A `Scenario` changes the car speeds and the levels of traffic stress of the
streets for one call (the packages' `new_carspeeds`, `carspeed_scale` and
`new_lts`). The network itself is left as it is, so one network serves
every scenario. It goes in the `scenario` field of `RouteParams`,
`TransitParams` and `ItineraryParams`; the default changes nothing.

```rust,ignore
let mut s = Scenario::default();
s.car_speeds = CarSpeeds::ScaleByWay(vec![(27184648, 0.5)]); // one OSM way at half speed
s.car_speed_scale = 0.8;                                    // every other street
s.lts = LtsChange::ByWay(vec![(27184648, 1)]);
let mut p = RouteParams::default();
p.scenario = s;
```

- `car_speeds` (`new_carspeeds` in the packages):
  - `CarSpeeds::ScaleByWay(vec![(osm_way_id, factor)])` scales the car
    speed of the way's edges; 0 forbids cars on them;
  - `CarSpeeds::KmhByWay(vec![(osm_way_id, kmh)])` sets the speed in km/h;
    0 forbids cars;
  - `CarSpeeds::ByPolygon(vec![SpeedPolygon::new(polygons, factor, priority)])`
    scales the edges a polygon meets; where polygons overlap, the highest
    priority wins (ties: the longest overlap).
- `car_speed_scale` (`carspeed_scale`, default 1) scales every edge
  that `car_speeds` does not change.
- `lts` (`new_lts`): `LtsChange::ByWay(vec![(osm_way_id, level)])`, or
  `LtsChange::ByLine(vec![LtsLine::new(points, level)])`, where each street
  segment takes the level of the closest line.

OSM way ids are those of `street_edges` (see
[Inspecting a network](inspect.md)). Polygons and lines are `[lon, lat]`
degrees; a polygon is a shell then its holes, every ring closed. Invalid
values (a negative or non-finite factor, open rings, self-crossing
polygons) are rejected with `RouteError::Invalid`.

The scenario applies to the street searches from the origins
(direct trips and the access to public transport); the egress from the
stops and the walking transfers use the network as built. Detailed itineraries route every street leg on the scenario.

## Example

```rust,ignore
{{#include ../../../crates/peabiru-core/examples/scenarios.rs}}
```

```text
car, as built:           184 min
car, all speeds x 0.7:   210 min
car, primary 20 km/h:    186 min (88 ways)
car, x 0.5 near origin:  217 min
bicycle, as built:       358 min
bicycle, LTS 3-4 to 2:   268 min (914 ways)
```

With the stressful streets calmed to level 2, a cyclist with the default
`max_lts = 2` rides on them instead of walking the bicycle.

## Public transport: a network with another timetable

A `Scenario` changes the streets for one call. A change to public
transport gives a new `Network` instead: `apply_transit_scenario(&network,
&modifications)` (the packages' `apply_transit_scenario()`), which every
function takes like any other network. The network it came from is not
touched. The two share the streets, the stops and the walking tables by
reference count, and only the trips of the patterns that change are
copied, so applying a scenario to a city takes well under a second.

```rust,ignore
use peabiru_core::{
    apply_transit_scenario, transit_scenario_summary, TransitChange, TransitModification,
};

// twice the departures of a route in the morning
let mut peak = TransitModification::scale_frequency(["T9"], 2.0);
peak.start = Some(6 * 3600);
peak.end = Some(9 * 3600);
// 20% faster between two stops, in one direction
let stretch = TransitChange::AdjustSpeed {
    factor: 1.2,
    from_stop_id: Some("poa_eptc:3407".into()),
    to_stop_id: Some("poa_eptc:5529".into()),
};
let mut lane = TransitModification::new(stretch, ["T9"]);
lane.direction_id = Some(0);
// two routes taken out
let closed = TransitModification::remove_trips(["A141", "A142"]);

let scenario = apply_transit_scenario(&network, &[peak, lane, closed])?;
let summary = transit_scenario_summary(&scenario); // one row per modification
let after = travel_time_matrix(&scenario, &origins, &destinations, &params)?;
```

A `TransitModification` is a `TransitChange` (`ScaleFrequency { factor }`,
`RemoveTrips` or `AdjustSpeed { factor, from_stop_id, to_stop_id }`) for
the trips of `route_ids`, narrowed by `direction_id`, `patterns`,
`trip_ids` and the time of day from `start` to `end` (seconds; a scheduled
trip is in it when it leaves its first stop then, a frequency period for
the part inside it). Modifications are applied in order; one that selects
no trip is a `RouteError::Invalid` that names it and the step at which the
selection became empty. The rules of each change are in the documentation
of `TransitChange`. Patterns keep their indices, so `transit_patterns()`
and `transit_supply()` of the two networks compare row by row, and a
scenario network is saved (`Network::save`) with its summary.

Three more changes act on the lines: `AddStops { stops }` (new stops,
linked to a copy of the streets as a build links them), `AddRoute { .. }`
(a route by headway along a list of stops) and `Reroute { .. }` (the
selected trips go another way between two of their stops). Their
constructors take what has no default:

```rust,ignore
use peabiru_core::{HeadwayPeriod, NewStop, StretchTimes, TransitModification};

let stop = TransitModification::add_stops([NewStop::new("new:1", -30.03, -51.22)]);
// every 10 minutes from 6:00 to 20:00, at 20 km/h along the streets
let line = TransitModification::add_route(
    "N1",
    ["poa_eptc:100", "new:1", "poa_eptc:215"],
    [HeadwayPeriod::new(6 * 3600, 20 * 3600, 600)],
    StretchTimes::Speed(20.0),
);
// the trips of T9 call at the new stop between two of their stops
let way = TransitModification::reroute(
    ["T9"],
    "poa_eptc:100",
    "poa_eptc:215",
    ["new:1"],
    StretchTimes::Times(vec![120, 150]),
);
let lines = apply_transit_scenario(&network, &[stop, line, way])?;
```

A scenario with new stops holds its own streets and walking tables (those
around the new links computed again); one with new routes or other ways
shares the streets and the walking distances and finds the transfers
again. `TransitScenarioSummary::stops_added` counts the stops.
