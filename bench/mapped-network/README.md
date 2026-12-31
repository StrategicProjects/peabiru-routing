# Networks used from their file, and for cars alone

A network saved with `--save-network FILE --mappable`
(`Network::save_mappable()`) is used where it is by every command that is given
it (`Network::open()`): its streets, their names and the car hierarchy are looked
at in the file as a call needs them, and not read before. `--car-only`
(`BuildOptions::car_only`) leaves out what a car does not need. These are the
sizes of the files of two countries, and what a process that gives driving
directions waits for and takes, with the file used where it is and read whole.

`run.py` makes everything again from the OpenStreetMap extracts and writes
`results.json`:

    cargo build --release -p peabiru-cli
    python3 bench/mapped-network/run.py --work DIR chile=chile.osm.pbf argentina=argentina.osm.pbf

Results of 2026-12-31 on an Apple M2 Pro with 16 GB of memory, in use by other
programs too (four of its cores were busy). All the networks have the names of the streets and
the car hierarchy. Brazil was not run, for want of free memory.

## Size of the file

In MB (millions of bytes), by what `peabiru info FILE --sections` lists.

| | Chile | Chile, cars alone | Argentina | Argentina, cars alone |
|---|---:|---:|---:|---:|
| Street vertices | 1,690,288 | 1,213,252 | 3,073,780 | 2,560,964 |
| Directed edges | 4,327,938 | 2,947,472 | 8,620,182 | 7,215,438 |
| Vertices and edges (`VERT`, `EDGE`, `ADJC`) | 139 | 96 | 272 | 228 |
| Lines of the streets (`GEOM`) | 135 | 83 | 122 | 97 |
| Spatial index (`SIDX`) | 29 | 22 | 102 | 92 |
| Names (`NAME`) | 15 | 11 | 24 | 20 |
| Turn restrictions (`TURN`) | 1 | 1 | 1 | 1 |
| Car hierarchy (`CARH`, `CARU`, `CARD`) | 243 | 237 | 799 | 794 |
| **File used where it is** | **561** | **450** | **1,320** | **1,232** |
| File that is read whole (format 3) | 513 | 417 | 1,227 | 1,153 |

Being used where it is costs 7 to 9 % of the file: the lists of the edges of
each vertex, which are otherwise made again when it is read. Cars alone save 20 % in
Chile and 7 % in Argentina, whose extract has few paths; the hierarchy, more
than half of the file in Argentina, is of car trips either way.

## The first answer of a process

`driving_directions()` for one trip, in a new process, in milliseconds since
it began to open or to read the file: medians of five processes. *Cold* is a
file of which the system has nothing in memory, *warm* one it has whole there
(checked with `mincore()`).

| | Chile | Chile, cars alone | Argentina | Argentina, cars alone |
|---|---:|---:|---:|---:|
| **Until the network is there** |  |  |  |  |
| Opened, cold | 5.5 | 5.5 | 5.8 | 6.4 |
| Opened, warm | 4.2 | 3.7 | 8.6 | 7.3 |
| Read whole, cold | 1,035 | 765 | 3,020 | 2,926 |
| Read whole, warm | 854 | 853 | 2,806 | 3,342 |
| Read whole, format 3, warm | 850 | 721 | 2,808 | 3,039 |
| **Until the first directions, a trip across the country** |  |  |  |  |
| Opened, cold | 673 | 634 | 1,291 | 1,544 |
| Opened, warm | 17 | 15 | 25 | 23 |
| Read whole, cold | 1,044 | 771 | 3,039 | 2,945 |
| Read whole, warm | 861 | 863 | 2,813 | 3,384 |
| **The same, a trip within 20 km** |  |  |  |  |
| Opened, cold | 230 | 192 | 107 | 99 |
| Opened, warm | 7 | 10 | 9 | 9 |

A trip across the country (495 km in Chile) passes by thousands of
edges that are all over the file, and with a cold file each is waited for
once. The trips after it cost what they do on a network in memory: over 1,000
random trips across Chile the median is 5.4 ms opened and 5.8 ms read whole,
with a warm file.

## Memory

The peak of the process in MB, with a warm file. *Resident* counts the pages of the file
that were used, which the system takes back when it needs room and reads
again if asked; *own* is the footprint without them, which it cannot
take back.

| | Chile | Chile, cars alone | Argentina | Argentina, cars alone |
|---|---:|---:|---:|---:|
| **Opened**, resident (own) |  |  |  |  |
| 1 trip within 20 km | 38 (2) | 37 (2) | 20 (2) | 20 (2) |
| 1 trip across the country | 108 (3) | 103 (3) | 212 (4) | 208 (4) |
| 1,000 trips across the country | 511 (9) | 430 (9) | 1,235 (7) | 1,165 (7) |
| **Read whole**, own |  |  |  |  |
| 1 trip across the country | 747 | 682 | 1,827 | 1,702 |
| 1,000 trips across the country | 754 | 687 | 1,830 | 1,706 |
| 1 trip across the country, format 3 | 1,053 | 617 | 1,936 | 1,782 |

`peabiru verify`, the check of the whole file that opening leaves out, takes
1.8 s for Chile and 6.5 s for Argentina, with 3 MB of its own.

## Cars alone, the same trips

The directions of 5,000 random trips were asked of the whole network and of
the one for cars alone, in each country and in Helsinki (3,000 trips there): every trip has the same
seconds and the same directions, and every point is linked to the same
place. A point is linked to the nearest street that a car may use, on both,
so streets that are not there are not missed.

Without the hierarchy, where trips are searched for, the seconds are the same
too (1,000 trips within 20 km in Chile, 3,000 in Helsinki); 16 of those of Chile go by
another way that takes the same time. `run.py` does not make these networks, nor those of Helsinki.
Their files show what cars alone save where the hierarchy does not weigh:

| MB, used where it is | All streets | Cars alone | |
|---|---:|---:|---:|
| Chile, with the hierarchy | 561 | 450 | -20 % |
| Chile, without | 318 | 213 | -33 % |
| Helsinki, with the hierarchy | 117 | 65 | -44 % |
| Helsinki, without | 75 | 27 | -63 % |
