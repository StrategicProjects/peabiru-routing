# Driving directions

[`driving_directions()`][peabiru.driving_directions] gives what a driver is
told along the fastest car trip of each pair of points: one row per
maneuver, with the street that follows, the metres and seconds to the next
one, and the line between the two. The names come from OpenStreetMap, so the
network has to be built with `street_names=True`; any other is an error.

```python
import peabiru

network = peabiru.build_network(
    peabiru.sample_data_path(), n_threads=2, street_names=True
)
points = peabiru.sample_points()
steps = peabiru.driving_directions(
    network, points.iloc[[0]], points.iloc[[20]], drop_geometry=True, n_threads=2
)
print(steps[["type", "modifier", "name", "destination", "distance", "duration"]].to_string())
```

```text
        type      modifier                             name                                                destination  distance  duration
0     depart          None              Viaduto do Glicério  Alternativa Radial Leste;Brás;Parque Dom Pedro;Zona Norte       351        26
1   new name      straight              Viaduto 31 de Março                                                       None       609        49
2       turn   slight left                             None                                Elevado;Zona Sul;Zona Oeste       133        10
3   new name      straight        Viaduto Antônio Nakashima                                                       None       368        33
4       turn          left              Parque Dom Pedro II                                Elevado;Zona Sul;Zona Oeste        82        35
5   new name      straight                 Rua Dom Pedro II                                                       None       237        19
6       turn  slight right                             None                                                       None       104        11
7       turn  slight right          Avenida Prefeito Passos                                                       None       222        22
8       turn  slight right               Rua Teixeira Leite                                                    Cambuci       289        38
9    on ramp   slight left                             None                         Zona Sul;Av. 23 de Maio;Zona Oeste       484        33
10  new name      straight       Avenida Radial Leste-Oeste                                                       None       678        52
11  new name      straight  Viaduto Júlio de Mesquita Filho                                                       None       406        30
12  new name      straight            Rua Quatorze de Julho                                                       None       225        21
13  new name         right                 Rua São Domingos                                                       None       218        31
14      turn          left               Rua Major Quedinho                                                       None       177        46
15      turn         right                Rua Santo Antônio                                                       None       356        45
16      turn         right                             None                                                       None       208        32
17      turn          left                             None                                                       None       195        51
18    arrive          None                Rua Santo Antônio                                                       None         0         0
```

As in [Detailed itineraries](itineraries.md), points are paired row by row
unless `all_to_all=True`, and pairs without a car trip have no rows. Without
`drop_geometry` the result is a GeoDataFrame, with the line driven from each
maneuver to the next.

`type` and `modifier` are words of a fixed list, those of the route steps of
[OSRM](https://project-osrm.org), to write the instructions from in any
language. For instance:

```python
def say(step):
    way = step["name"] or step["destination"] or "the road"
    if step["type"] == "depart":
        return f"Start on {way}"
    if step["type"] == "arrive":
        return "You have arrived"
    if step["modifier"] == "straight":
        return f"Go on along {way}"
    return f"Take {way}, {step['modifier']}"


for _, step in steps.iloc[:6].iterrows():
    print(f"{say(step)} ({step['distance']} m)")
```

```text
Start on Viaduto do Glicério (351 m)
Go on along Viaduto 31 de Março (609 m)
Take Elevado;Zona Sul;Zona Oeste, slight left (133 m)
Go on along Viaduto Antônio Nakashima (368 m)
Take Parque Dom Pedro II, left (82 m)
Go on along Rua Dom Pedro II (237 m)
```

The way is the fastest one. Each point meets the nearest street that a car may
use, one-way streets included but not motorways, tunnels and covered ways, and
the car leaves a one-way street, or arrives by it, in its direction. An origin
whose nearest place on a street is a junction is at the junction: the car
leaves by any of the streets there, whichever serves the trip best. When no
trip gets to the one-way street of a destination within the time limits, the
destination meets the nearest street with two ways instead.
`detailed_itineraries()` and the travel time matrices leave the one-way streets
out: their points meet the nearest street with two ways. Where both points of a
pair meet the same streets by either rule, and the origin is not at a junction,
the way is that of `detailed_itineraries()` with `mode="CAR"`; near one-way
streets the two trips can start and end on other streets and take other times,
and from a junction the itinerary, which leaves it along the street that the
point meets, can take longer.

The distances, the durations and the lines are of what is driven: the metres
and the seconds along the streets, from where the origin meets its street to
where the destination meets its own. The way between each point and its street
is in none of them. `detailed_itineraries()` and the travel time matrices do
count it, on foot at `walk_speed`, so their times are longer for points away
from a street. `max_trip_duration` is a limit for the time driven here, and for
that longer time in them.

What gets a maneuver and what does not is in the notes of
[`driving_directions()`][peabiru.driving_directions].
For the directions along a GPS trace or a line, see [Map
matching](map-matching.md).

## Large networks

Across a city a car trip is found in milliseconds. Across a country it can take
seconds, as the search goes over much of the network. A network built with
`car_hierarchy=True` has its car trips prepared, and finds them by looking at
some hundreds of places:

```python
prepared = peabiru.build_network(
    peabiru.sample_data_path(), n_threads=2, street_names=True, car_hierarchy=True
)
again = peabiru.driving_directions(
    prepared, points.iloc[[0]], points.iloc[[20]], drop_geometry=True, n_threads=2
)
print(prepared.info()["car_hierarchy"], again["duration"].sum() == steps["duration"].sum())
```

```text
True True
```

The travel times are the same, to the second. Where several ways take the same
time another of them may be given, so that streets and metres can differ.

The price is paid when the network is built, and in the size of the network, so
that it is worth it for large ones that are kept, with
[`save_network()`][peabiru.save_network] or `cache=True`. Measured on the whole
of three countries, with random trips between their streets, on a laptop with
16 GB of memory:

| | Chile | Argentina | Brazil |
|---|---|---|---|
| Build, without and with | 10 s, 20 s | 12 s, 81 s | 86 s, 274 s |
| Saved network, without and with | 0.26 GB, 0.50 GB | 0.40 GB, 1.2 GB | 1.8 GB, 4.8 GB |
| Finding the way of a trip, without and with | 0.4 s, 0.2 ms | 0.6 s, 0.6 ms | 9 s, 1.5 ms |
| First trip after starting, reading the file included | 0.7 s, 0.6 s | 6.7 s, 2.2 s | 36 s, 13 s |

[`detailed_itineraries()`][peabiru.detailed_itineraries] and
[`trip_options()`][peabiru.trip_options] use it too, for their direct car trips,
and so does [`match_trace()`][peabiru.match_trace] between points more than 1 km
apart. Travel time matrices, [`accessibility()`][peabiru.accessibility],
[`isochrone()`][peabiru.isochrone] and car trips to and from public transport do
not. A call that changes the speeds of cars (`new_carspeeds`, `carspeed_scale`)
searches without it.

### Using the network from its file

Of a saved network of a country a trip needs a small part. Saved with
`mappable=True`, the file is used by [`load_network()`][peabiru.load_network]
where it is: the streets, their names and the car hierarchy are looked at in it
as a call needs them, and nothing of them is read before.

```python
import os
import tempfile

path = os.path.join(tempfile.mkdtemp(), "spo.network")
peabiru.save_network(prepared, path, mappable=True)
peabiru.verify_network(path)

mapped = peabiru.load_network(path)
again = peabiru.driving_directions(
    mapped, points.iloc[[0]], points.iloc[[20]], drop_geometry=True, n_threads=2
)
print(again["duration"].sum() == steps["duration"].sum())
```

```text
True
```

It is worth it for large networks, for computers with little memory, and for
programs that ask for a few trips. With the names of the streets and the car
hierarchy, in both ways:

| | Chile | Argentina |
|---|---|---|
| File, read whole and used from the file | 513 MB, 561 MB | 1.23 GB, 1.32 GB |
| Loading it | 0.9 s, 4 ms | 2.8 s, 9 ms |
| First directions across the country | 0.9 s, 17 ms | 2.8 s, 25 ms |
| The same, with nothing of the file in memory yet | 1.0 s, 0.7 s | 3.7 s, 1.3 s |
| Memory after them | 1.1 GB, 3 MB | 1.9 GB, 4 MB |
| Pages of the file in use | none, 105 MB | none, 210 MB |

The system keeps the pages in use while there is room and takes them back
when there is not. `load_network()` does not check all of such a file, so call
[`verify_network()`][peabiru.verify_network] once after it was copied or
downloaded: it takes 2 seconds for Chile and 6.5 for Argentina. Do not write to
the file while a network uses it; `save_network()` replaces it safely. On
Windows the file is read whole.

### Cars alone

`build_network(car_only=True)` keeps only the streets a car may use. Any other
mode is an error, and the directory must have no GTFS feeds. Car trips take the
same time, to the second, as on a network of all the streets of the same `.pbf`
file. (Where a network also has GTFS feeds, the stops cut the streets they are
on and the time of each part is rounded up to a whole second, so car trips take
longer: 1.5 seconds on average in Helsinki, and 19, with a minute and a half at
most, in Porto Alegre, where they pass more stops.)

```python
import shutil

streets = tempfile.mkdtemp()
shutil.copy(os.path.join(peabiru.sample_data_path(), "spo_osm.pbf"), streets)
cars = peabiru.build_network(
    streets, n_threads=2, street_names=True, car_hierarchy=True, car_only=True
)
every = peabiru.build_network(streets, n_threads=2, street_names=True)

def seconds(network):
    return peabiru.driving_directions(
        network, points.iloc[[0]], points.iloc[[20]], drop_geometry=True, n_threads=2
    )["duration"].sum()

print(cars.info()["car_only"], seconds(cars) == seconds(every))
```

```text
True True
```

How much smaller the network is depends on how many of its streets are paths.
The hierarchy is of car trips either way, so that with it a country is only 7
to 20% smaller:

| Saved network, of all streets and for cars alone | Chile | Argentina | Helsinki |
|---|---|---|---|
| With the car hierarchy | 561 MB, 450 MB | 1.32 GB, 1.23 GB | 117 MB, 65 MB |
| Without it | 318 MB, 213 MB | | 75 MB, 27 MB |

## Tolls, ferries and unpaved streets

A network built with `road_features=True` knows which streets have a toll,
which are unpaved, and the ferries that take cars, which become ways to go. Its
directions say how many metres of each there are, and `avoid` keeps trips off
any of `"toll"`, `"ferry"` and `"unpaved"`:

```python
marked = peabiru.build_network(
    streets, n_threads=2, street_names=True, road_features=True
)
off = peabiru.driving_directions(
    marked, points.iloc[[0]], points.iloc[[20]], avoid=["toll", "unpaved"],
    drop_geometry=True, n_threads=2
)
print(off[["distance", "toll_distance", "ferry_distance", "unpaved_distance"]].sum().to_dict())
print(off["not_avoided"].unique())
```

```text
{'distance': 5342, 'toll_distance': 0, 'ferry_distance': 0, 'unpaved_distance': 0}
['']
```

(No street of the sample has any of the three.) It is a ban, however much longer
the way is. The streets of the two points may have what is avoided, and so may
the fastest way out of a place that has nothing else around it. When there is
still no trip within the time limits, as few as possible are given up, tolls
first and unpaved streets last, and `not_avoided` says which: `"toll"`, or
`"toll;ferry"` for two.

A destination on a one-way street meets the nearest street with two ways instead
only when no trip gets to its own within the time limits, whatever is given up.

[`detailed_itineraries()`][peabiru.detailed_itineraries] takes `avoid` too, with
`mode="CAR"`, and has the same four columns, of the whole trip. The travel time
matrices, [`accessibility()`][peabiru.accessibility],
[`isochrone()`][peabiru.isochrone], [`trip_options()`][peabiru.trip_options] and
[`match_trace()`][peabiru.match_trace] avoid nothing, but may take the ferries.

Many streets have no tag of their surface in OpenStreetMap, above all in the
countryside. They are taken for unpaved by their class and by how many streets
there are around them, which is a guess: the notes of
[`build_network()`][peabiru.build_network] have the rule.

### Slower on bad surfaces

With `surface_speeds=True` cars are slower on rough paving, cobblestones,
gravel, earth and sand, and no faster than the `smoothness` of a street lets
them, in every function. The values are peabiru's own choice and can be replaced
one by one:

```python
slower = peabiru.build_network(
    streets, n_threads=2, street_names=True,
    surface_speeds={"gravel": 0.5, "cobble": 0.6, "paved": 0.9}
)
print(seconds(every), seconds(slower))
```

```text
583 629
```

## The format of OSRM

With `format="osrm"` each pair has one text: the JSON of a route answer in
the format of OSRM's route service, whose steps are the maneuvers, for the
programs that read those.

```python
import json

answers = peabiru.driving_directions(
    network, points.iloc[[0]], points.iloc[[20]], format="osrm", n_threads=2
)
answer = json.loads(answers["osrm"].iloc[0])
route = answer["routes"][0]
print(answer["code"], route["distance"], route["duration"], route["legs"][0]["summary"])
print(json.dumps(route["legs"][0]["steps"][1]["maneuver"], indent=2))
```

```text
Ok 5342 584 Viaduto 31 de Março, Avenida Radial Leste-Oeste
{
  "location": [
    -46.6267876,
    -23.554261
  ],
  "bearing_before": 39,
  "bearing_after": 50,
  "type": "new name",
  "modifier": "straight"
}
```

`geometry` is how the lines are written (`"polyline6"`, the default,
`"polyline"` or `"geojson"`) and `driving_side` the side of the road the
steps report. A pair without a trip has a row too, with the code `NoRoute`.

### Differences from OSRM's steps

The steps are not always those OSRM would give for the same way: every road
that ends at another, to both sides, is an `end of road`; a `new name` is
told only when both the name and the number change and the street is followed
for 200 m; `rotary` and `roundabout turn` are not used; two turns to opposite
sides less than 30 m apart that go straight on are one junction; the bearing
of a ring is that at its junction; and every way out of a ring open to cars
counts for `exit`, but for the service ways passed (`highway=service`:
driveways, car parks).
