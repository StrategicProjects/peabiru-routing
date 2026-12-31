# Car hierarchy: what it costs and what it gives

A network built with `--car-hierarchy` (`BuildOptions::car_hierarchy`) keeps a
contraction hierarchy of its car trips, with the turn costs and the turn
restrictions inside. These are the costs of making it and the times of the trips with it and
with the search that answers without it, for three countries.

`run.py` makes everything again from the OpenStreetMap extracts and writes
`results.json`:

    cargo build --release -p peabiru-cli
    python3 bench/car-hierarchy/run.py --work DIR chile=chile.osm.pbf argentina=argentina.osm.pbf

Results of 2026-12-30 on an Apple M2 Pro with 16 GB of memory, in use by other
programs too. Memory is the peak of the process.

| | Chile | Argentina | Brazil |
|---|---:|---:|---:|
| Street vertices | 1,690,288 | 3,073,780 | 13,077,475 |
| Directed edges | 4,327,938 | 8,620,182 | 34,887,860 |
| Turn restrictions (with via ways) | 19,649 (1,651) | 17,106 (1,368) | 121,274 (4,093) |
| **Making it** |  |  |  |
| Nodes (for restrictions with via ways alone) | 2,699,219 (1,616) | 6,532,544 (1,273) | 29,282,312 (2,787) |
| Arcs of the graph | 6,989,225 | 18,873,035 | 81,662,781 |
| Arcs kept, shortcuts among them | 16,065,692 | 57,217,018 | 213,750,784 |
| Contraction alone, on a saved network | 13 s, 1.4 GB | 86 s, 2.8 GB | 211 s, 10.7 GB |
| Build without it | 10 s, 2.5 GB | 12 s, 2.9 GB | 86 s, 12.9 GB |
| Build with it | 20 s, 2.5 GB | 81 s, 2.9 GB | 274 s, 12.1 GB |
| File without it | 256 MB | 403 MB | 1,791 MB |
| Its sections of the file | 243 MB | 800 MB | 3,056 MB |
| **Trips anywhere in the country** |  |  |  |
| Hierarchy: mean, 95 %, nodes | 0.21 ms, 0.43 ms, 378 | 0.59 ms, 0.92 ms, 910 | 1.47 ms, 2.56 ms, 1,009 |
| Search: mean, 95 %, nodes | 401 ms, 1.0 s, 897,906 | 637 ms, 1.9 s, 1,219,174 | 9.0 s, 17.2 s, 11,693,241 |
| **Trips within 20 km** |  |  |  |
| Hierarchy: mean, 95 %, nodes | 0.08 ms, 0.16 ms, 201 | 0.12 ms, 0.30 ms, 268 | 0.12 ms, 0.25 ms, 186 |
| Search: mean, 95 %, nodes | 25 ms, 85 ms, 64,012 | 9.69 ms, 38 ms, 25,118 | 15 ms, 92 ms, 30,560 |
| **One trip in a new process, reading the file included** |  |  |  |
| Hierarchy | 0.6 s, 1.0 GB | 2.2 s, 1.9 GB | 12.6 s, 7.5 GB |
| Search | 0.7 s, 1.2 GB | 6.7 s, 2.2 GB | 35.9 s, 7.9 GB |

The times are of one thread and one trip at a time, each with its path and
its edges; 5,000 random pairs by the hierarchy and 40 by the search (20 in
Brazil). The extra time of the search in a new process is in tables of the whole network
that it makes for its first trip; with the hierarchy they are not made.
Half of the time of reading Brazil with its hierarchy (6 s of 10) is the check of every
shortcut of the file.

## The same seconds

In each country the trips by both were compared for pairs anywhere, within
20 km, with limits of 240 and 15 minutes, with a given direction at the start,
and from where the turn restrictions with via ways start: 18,000 pairs in
Chile, 2,400 in Argentina and 1,200 in Brazil. All have the same seconds, or
no trip in both, and the edges of every trip, added up by code of its own, give those
seconds and break no turn restriction. Of the trips anywhere in Brazil, more
than half go by another way of the same seconds; within 20 km, one in twenty.
