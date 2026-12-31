# Against OSRM: driving directions and map matching

Two comparisons of what peabiru tells about a car trip with what
[OSRM](https://project-osrm.org/) tells on the same OpenStreetMap extract:
the maneuvers of `peabiru directions` against the steps of OSRM's routes, and
`peabiru match` against OSRM's match service on traces made from known
routes. They are not tests: the two engines draw different lines at many
junctions by design. They show where the differences are, and were used to
adjust the rules of the maneuvers.

## What is needed

An OSRM server on the extract, with the car profile and room for long traces
(without `--max-matching-size` most requests are refused):

    docker run --rm -t -v "$PWD/osrm:/data" ghcr.io/project-osrm/osrm-backend:v5.27.1 \
        osrm-extract -p /opt/car.lua /data/helsinki.osm.pbf
    docker run --rm -t -v "$PWD/osrm:/data" ghcr.io/project-osrm/osrm-backend:v5.27.1 \
        osrm-partition /data/helsinki.osrm
    docker run --rm -t -v "$PWD/osrm:/data" ghcr.io/project-osrm/osrm-backend:v5.27.1 \
        osrm-customize /data/helsinki.osrm
    docker run -d --rm --name osrm -p 127.0.0.1:5011:5000 -v "$PWD/osrm:/data" \
        ghcr.io/project-osrm/osrm-backend:v5.27.1 \
        osrm-routed --algorithm mld --max-matching-size 20000 /data/helsinki.osrm

The network of the same extract, with the names of its streets, and points
(`helsinki-points.csv`: 70 places of the Helsinki region):

    peabiru info osrm/helsinki.osm.pbf --street-names --save-network helsinki.network

`match_vs_osrm.py` needs `shapely`.

## Driving directions

    peabiru directions helsinki.network --origins bench/osrm/helsinki-points.csv --all-to-all > directions.csv
    python3 bench/osrm/directions_vs_osrm.py directions.csv http://127.0.0.1:5011 400 7

The line of each of our trips is given to OSRM's match service, so that it
describes the same way, and its steps are paired with our maneuvers by place
(25 m). Helsinki, extract of 2026-12-30, OSRM 5.27.1, 400 trips (seed 7), on
2026-12-31:

| | |
|---|---:|
| Maneuvers of ours paired with an OSRM step | 6,105 |
| of the same type | 5,312 (87.0%) |
| Ours with no OSRM step within 25 m | 399 |
| OSRM steps with no maneuver of ours | 512 |
| Trips whose request failed (lines too long for a request) | 47 |

The largest groups of pairs of different types (the script prints them
all): our `end of road` where OSRM says `turn` (we say it at every T
junction), our `new name` and `on ramp` where it says `turn`, and its
`rotary`, which is a `roundabout` here. Examples of each kind are written
beside the table of directions (`directions.csv.osrm-examples.json`).

## Map matching

    peabiru directions helsinki.network --origins bench/osrm/helsinki-points.csv --all-to-all \
        --format osrm --geometry geojson > traces/truth.jsonl
    python3 bench/osrm/make_traces.py traces 250 1313
    for kind in clean dense3 gps8 sparse800 noise15; do
        peabiru match helsinki.network --trace traces/$kind.geojson --table route --format geojson \
            > traces/$kind.out.geojson
    done
    peabiru match helsinki.network --trace traces/noise15.geojson --table route --format geojson \
        --gps-accuracy 15 --radius 60 > traces/noise15b.out.geojson
    python3 bench/osrm/match_vs_osrm.py traces http://127.0.0.1:5011

250 routes of more than 2 km are turned into traces of five kinds (see
`make_traces.py`), matched by both, and what comes back is measured against
the route, by length: recall is the share of the route that the matched
lines follow (within 4 m), precision the share of the matched lines that
follows the route. OSRM is asked with `tidy=false` and a radius per point of
5 m, or 10 m for `gps8` and `noise15` and 15 m for the last row. Same
extract and versions, on 2026-12-31:

| Trace | | Recall | Precision | Pieces |
|---|---|---:|---:|---:|
| The route itself | peabiru | 100.00% | 100.00% | 250 |
| | OSRM | 99.92% | 99.92% | 257 |
| A point every 5 m, 3 m of noise | peabiru | 99.97% | 99.99% | 250 |
| | OSRM | 99.36% | 58.10% | 4,779 |
| Every 12 m, 8 m of correlated noise | peabiru | 99.47% | 99.44% | 250 |
| | OSRM | 99.41% | 98.53% | 267 |
| Every 800 m, 3 m of noise | peabiru | 99.36% | 99.42% | 250 |
| | OSRM | 98.30% | 99.21% | 250 |
| Every 30 m, 15 m of noise, defaults | peabiru | 98.66% | 97.03% | 393 |
| | OSRM | 96.24% | 52.30% | 1,366 |
| The same, `--gps-accuracy 15 --radius 60` | peabiru | 98.82% | 97.60% | 297 |
| | OSRM | 94.53% | 56.65% | 762 |

"Pieces" are the matched lines in all: one per route is the best. The low
precision of OSRM on dense and on very noisy traces goes with the many
pieces it cuts them into when asked with `tidy=false`; its `tidy` option,
which thins dense traces first, was not measured here.
