# Map matching

[`match_trace()`][peabiru.match_trace] finds the streets that a line, or the
points of a GPS trace, follow by car. Here are the points of a drive, a few
metres off the streets:

```python
import pandas as pd
import peabiru

network = peabiru.build_network(
    peabiru.sample_data_path(), n_threads=2, street_names=True
)
ride = pd.DataFrame({
    "lon": [-46.6295, -46.6290, -46.6291, -46.6309, -46.6330, -46.6351, -46.6368, -46.6387,
            -46.6407, -46.6426, -46.6445, -46.6454, -46.6434, -46.6434, -46.6416, -46.6409],
    "lat": [-23.5560, -23.5547, -23.5559, -23.5563, -23.5564, -23.5564, -23.5562, -23.5559,
            -23.5555, -23.5552, -23.5544, -23.5530, -23.5527, -23.5511, -23.5503, -23.5499],
})
route = peabiru.match_trace(network, ride, drop_geometry=True, n_threads=2)
print(route.drop(columns="edge_ids").to_string())
```

```text
  trace_id  stretch  matched  first_point  last_point  distance  duration
0        1        1     True            1          16      2913       381
```

Without `drop_geometry` the result is a GeoDataFrame, with the line driven.
`edge_ids` has every street edge driven, in order, as
[`street_edges()`][peabiru.street_edges] takes them:

```python
streets = peabiru.street_edges(network, route["edge_ids"].iloc[0])
print(*streets["name"].dropna().unique(), sep="\n")
```

```text
Rua Doutor Lund
Viela dos Estudantes
Rua Helena Zerrener
Rua Conde de Sarzedas
Rua Glicério
Avenida Radial Leste-Oeste
Viaduto Jaceguai
Viaduto Júlio de Mesquita Filho
Rua Quatorze de Julho
Rua São Domingos
Rua Major Quedinho
Rua Santo Antônio
```

With `output="points"` there is one row per point: its street edge, the metres
along it (`offset`) and to it (`distance`), and its place there.

```python
places = peabiru.match_trace(network, ride, output="points", n_threads=2)
print(places[["point", "edge_id", "offset", "distance"]].head().round(1).to_string())
```

```text
   point  edge_id  offset  distance
0      1     3350    36.0       1.0
1      2     3348    26.2      12.7
2      3     3388    97.2       0.6
3      4     2072   120.3      10.8
4      5     4302    77.3       3.7
```

With `output="directions"` there is one row per maneuver, with the columns of
[`driving_directions()`](driving-directions.md). The names come from
OpenStreetMap, so this one needs a network built with `street_names=True`.

```python
steps = peabiru.match_trace(
    network, ride, output="directions", drop_geometry=True, n_threads=2
)
print(steps[["type", "modifier", "name", "distance"]].to_string())
```

```text
        type  modifier                             name  distance
0     depart      None                  Rua Doutor Lund        16
1       turn     right             Viela dos Estudantes       106
2       turn     right              Rua Helena Zerrener        87
3       turn     right            Rua Conde de Sarzedas        74
4       turn     right                     Rua Glicério       151
5    on ramp     right                             None       483
6   new name  straight       Avenida Radial Leste-Oeste       678
7   new name  straight  Viaduto Júlio de Mesquita Filho       406
8   new name  straight            Rua Quatorze de Julho       225
9   new name     right                 Rua São Domingos       218
10      turn      left               Rua Major Quedinho       178
11      turn     right                Rua Santo Antônio       291
12    arrive      None                Rua Santo Antônio         0
```

## Traces

A trace is any of:

- the path of a `.gpx`, `.kml`, `.geojson` or `.csv` file;
- a DataFrame of points with columns `lon` and `lat`, in the order they were
  passed by, and `trace_id` when there is more than one trace;
- a GeoDataFrame or GeoSeries of lines, or shapely lines.

[`read_trace()`][peabiru.read_trace] gives the points of a file as such a
table, to look at or to change first:

```python
from pathlib import Path

points = "".join(f'<trkpt lat="{p.lat}" lon="{p.lon}"/>' for p in ride.itertuples())
Path("ride.gpx").write_text(
    f"<gpx><trk><name>ride</name><trkseg>{points}</trkseg></trk></gpx>"
)
print(peabiru.read_trace("ride.gpx").head(3))
same = peabiru.match_trace(network, "ride.gpx", drop_geometry=True, n_threads=2)
print(same["edge_ids"].equals(route["edge_ids"]))
```

```text
  trace_id  point      lon      lat
0     ride      1 -46.6295 -23.5560
1     ride      2 -46.6290 -23.5547
2     ride      3 -46.6291 -23.5559
True
```

The id of a trace is the name of its track, placemark or feature, when no
other has it, and else its number.

## `radius` and `gps_accuracy`

`gps_accuracy` says how far the points are from where the car was: their
standard deviation, in metres. The default, 10, is for the points of a phone.
For a line drawn along the streets, 5 or less also gives back loops and side
streets of a few tens of metres, which 10 may take for errors of the points.
The line of an itinerary, for instance, gives its edges back (this needs
geopandas):

```python
import geopandas

points = peabiru.sample_points()
trip = peabiru.detailed_itineraries(
    network, points.iloc[[0]], points.iloc[[20]], mode="CAR", osm_link_ids=True, n_threads=2
)
line = peabiru.match_trace(network, trip, gps_accuracy=5, n_threads=2)
print(line["edge_ids"].iloc[0] == trip["edge_id_list"].iloc[0])
```

```text
True
```

`radius` is how far from a point its street may be, at most. Keep it at four
times `gps_accuracy` or more: with less, points that are on a street are left
out and the trace breaks into pieces. For noisy points raise both, as in
`gps_accuracy=20, radius=100`; a larger radius takes longer.

## Gaps

Where the points follow no street, the trace has a gap: a row with `matched`
False, the line it came with, no edges and no duration. This one leaves the
network after its fifth point and comes back:

```python
away = pd.DataFrame({"lon": [-46.660, -46.665, -46.660], "lat": [-23.570, -23.560, -23.550]})
gone = pd.concat([ride.iloc[:5], away, ride.iloc[11:]])
x = peabiru.match_trace(network, gone, drop_geometry=True, n_threads=2)
print(x.drop(columns="edge_ids").to_string())
```

```text
  trace_id  stretch  matched  first_point  last_point  distance  duration
0        1        1     True            1           5       829       156
1        1        2    False            5           9      7108      <NA>
2        1        3     True            9          13       697       115
```

There is a gap at the points with no street near enough, between two points
with no way from one to the other, or only one much longer than the straight
line (more than 100 m plus five times the larger of it and the usual distance
from one point to the next) or than 200 km, and where the points cross a street
without following it. A trace that follows no street at all is one gap, with a
warning.

A stretch starts at the place of its first point and ends at that of its last:
points that noise puts before the one or after the other are held there, so
that they add nothing to the distance. Points closer to each other than twice
`gps_accuracy` say nothing of where the car goes and are placed on the way
found by the others, even where that is farther than `radius` from them.

## What is not done

- The times of the points are not read: durations are those of the network,
  as in a car itinerary along the same way.
- Only the car is supported: any other `mode` is an error.
- A KMZ file has to be unzipped first.
- A car that turns round and goes back by less than five times
  `gps_accuracy` is taken for an error of the points.
- Between points far apart the fastest way is all there is to go by.

## The format of OSRM

With `output="directions"` and `format="osrm"` each trace has one text: the
JSON of an answer of OSRM's match service, for the programs that read those,
with a route per stretch along the streets (`matchings`) and the place of each
point (`tracepoints`, `null` in the gaps).

```python
import json

answers = peabiru.match_trace(
    network, ride, output="directions", format="osrm", n_threads=2
)
answer = json.loads(answers["osrm"].iloc[0])
matching = answer["matchings"][0]
print(answer["code"], matching["distance"], matching["duration"], matching["legs"][0]["summary"])
print(answer["tracepoints"][1])
```

```text
Ok 2913 381 Avenida Radial Leste-Oeste, Viaduto Júlio de Mesquita Filho
{'name': 'Rua Conde de Sarzedas', 'location': [-46.6289481, -23.5545965], 'distance': 12.659, 'matchings_index': 0, 'waypoint_index': None}
```

`geometry` and `driving_side` are those of
[`driving_directions()`](driving-directions.md#the-format-of-osrm). A trace on
no street has the code `NoMatch`.
