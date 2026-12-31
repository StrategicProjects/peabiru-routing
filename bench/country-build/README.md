# Building the network of a country: time and memory

What `peabiru build COUNTRY.osm.pbf --save-network FILE` takes, before and
after the build was made to read the extract a piece at a time and to keep
less while it works, for three countries and four kinds of network:

- *streets*: the streets alone;
- *names*: with their names (`--street-names`);
- *phone*: with the names and the car hierarchy (`--car-hierarchy`), what an
  app that gives driving directions needs;
- *phone, cars alone*: the same with `--car-only`.

`run.py` makes everything again from the OpenStreetMap extracts, compares the
files of the two programs and writes `results.json`:

    cargo build --release -p peabiru-cli
    python3 bench/country-build/run.py --work DIR --before OLD_PROGRAM chile=chile.osm.pbf argentina=argentina.osm.pbf brazil=brazil.osm.pbf

Results of 2026-12-31 on an Apple M2 Pro (10 cores) with 16 GB of memory.
*Before* is the commit `a5acb2e4`. **Each of the twelve files is the same, to the
last byte, before and after.**

## Memory

The most the process had, in MB (millions of bytes): the footprint of
macOS, which counts what the system has compressed or swapped too. With 16 GB of
memory, 12 GB in one process means swapping.

| | Extract | File | Before | After | |
|---|---:|---:|---:|---:|---:|
| **Chile** | 355 |  |  |  |  |
| Streets |  | 256 | 2,201 | 750 | -66 % |
| Names |  | 270 | 2,473 | 746 | -70 % |
| Phone |  | 513 | 2,478 | 780 | -69 % |
| Phone, cars alone |  | 417 | 2,481 | 761 | -69 % |
| **Argentina** | 441 |  |  |  |  |
| Streets |  | 403 | 2,884 | 924 | -68 % |
| Names |  | 427 | 2,624 | 967 | -63 % |
| Phone |  | 1,227 | 2,631 | 1,887 | -28 % |
| Phone, cars alone |  | 1,153 | 2,893 | 1,989 | -31 % |
| **Brazil** | 2,127 |  |  |  |  |
| Streets |  | 1,791 | 12,092 | 3,718 | -69 % |
| Names |  | 1,922 | 12,183 | 3,853 | -68 % |
| Phone |  | 4,978 | 12,783 | 6,593 | -48 % |
| Phone, cars alone |  | 4,825 | 12,059 | 7,219 | -40 % |

The same build differs from one run to the next, since the system takes back what a
program lets go of when it sees fit: the phone network of Brazil took
6.6, 6.7 and 7.5 GB in three runs, and that for cars alone 6.9, 7.2 and 7.3.

Without the hierarchy the peak is now that of the network itself, as its
edges are made, beside the coordinates of its nodes and the ways that are still
to come. With it, the peak is in the contraction. In Brazil that is
the network and its tables of nodes (2.7 GB), the arcs already kept (12 bytes
each, 2.4 GB, of 214 million in the end) and some 42 bytes for each of the 29
million nodes (1.2 GB); the graph of the nodes that are left shrinks as those grow.
Cars alone do not lower it: the whole network is
built first, because which streets are joined and where they are cut depends
on all of them, and the hierarchy is of car trips either way.

## Time

Seconds, and seconds of processor of all threads together. Other programs
were using the machine, so the first are rough: the second say more.

| | Before | After | Processor, before | Processor, after |
|---|---:|---:|---:|---:|
| **Chile** |  |  |  |  |
| Streets | 20 | 8 | 28 | 25 |
| Names | 16 | 8 | 27 | 25 |
| Phone | 22 | 16 | 81 | 71 |
| Phone, cars alone | 22 | 16 | 81 | 72 |
| **Argentina** |  |  |  |  |
| Streets | 15 | 9 | 30 | 30 |
| Names | 14 | 8 | 29 | 31 |
| Phone | 92 | 77 | 465 | 384 |
| Phone, cars alone | 93 | 89 | 470 | 389 |
| **Brazil** |  |  |  |  |
| Streets | 138 | 74 | 196 | 162 |
| Names | 129 | 46 | 197 | 163 |
| Phone | 348 | 297 | 1,317 | 1,118 |
| Phone, cars alone | 325 | 305 | 1,326 | 1,132 |

The lengths, angles and permissions of the edges are now worked out by all
threads, and not by one. The contraction alone took 47 s of processor instead of 65
in Chile (three runs of each), since each of its threads writes in cache lines
of its own. (The rows with the hierarchy were measured after that change and the
others before it: it touches nothing else.)

## Borders

A network holds the roads of its extract and no others, so a trip across a
border needs an extract that has both sides, and so does a trip inside one
country whose road goes through another: from Buenos Aires to Ushuaia there is
no trip in the extract of Argentina, because the road to Tierra del Fuego
passes through Chile. It takes an extract with both countries, such as one of
the continent or the two merged. (No such extract was built here.)
