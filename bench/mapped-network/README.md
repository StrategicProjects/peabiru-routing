# Networks used from their file, and for cars alone

A network saved with `--save-network FILE --mappable`
(`Network::save_mappable()`) is used where it is by every command that is given
it (`Network::open()`): its streets, their names and the car hierarchy are looked
at in the file as a call needs them, and not read before. `--car-only`
(`BuildOptions::car_only`) leaves out what a car does not need. These are the
sizes of the files of three countries, and what a process that gives driving
directions waits for and takes, with the file used where it is and read whole.

`run.py` makes everything again from the OpenStreetMap extracts and writes
`results.json`:

    cargo build --release -p peabiru-cli
    python3 bench/mapped-network/run.py --work DIR chile=chile.osm.pbf argentina=argentina.osm.pbf

Results of 2026-12-31 on an Apple M2 Pro with 16 GB of memory, in use by other
programs too (four of its cores were busy). All the networks have the names of the streets and
the car hierarchy. Brazil was run later the same day, with the program that
builds it in less memory (`bench/country-build/`) and one file or two on the disk
at a time (`--kinds`, `--forms`): its networks take 7.7 GB when read whole, half of
the memory of the machine.

## Size of the file

In MB (millions of bytes), by what `peabiru info FILE --sections` lists.

| | Chile | Chile, cars alone | Argentina | Argentina, cars alone | Brazil | Brazil, cars alone |
|---|---:|---:|---:|---:|---:|---:|
| Street vertices | 1,690,288 | 1,213,252 | 3,073,780 | 2,560,964 | 13,077,475 | 11,947,508 |
| Directed edges | 4,327,938 | 2,947,472 | 8,620,182 | 7,215,438 | 34,887,860 | 31,654,346 |
| Vertices and edges (`VERT`, `EDGE`, `ADJC`) | 139 | 96 | 272 | 228 | 1,112 | 1,010 |
| Lines of the streets (`GEOM`) | 135 | 83 | 122 | 97 | 786 | 736 |
| Spatial index (`SIDX`) | 29 | 22 | 102 | 92 | 269 | 255 |
| Names (`NAME`) | 15 | 11 | 24 | 20 | 132 | 123 |
| Turn restrictions (`TURN`) | 1 | 1 | 1 | 1 | 7 | 7 |
| Car hierarchy (`CARH`, `CARU`, `CARD`) | 243 | 237 | 799 | 794 | 3,056 | 3,043 |
| **File used where it is** | **561** | **450** | **1,320** | **1,232** | **5,362** | **5,173** |
| File that is read whole (format 3) | 513 | 417 | 1,227 | 1,153 | 4,978 | 4,825 |

Being used where it is costs 7 to 9 % of the file: the lists of the edges of
each vertex, which are otherwise made again when it is read. Cars alone save 20 % in
Chile, 7 % in Argentina, whose extract has few paths, and 4 % in Brazil; the hierarchy, more
than half of the file in Argentina and Brazil, is of car trips either way.

## The first answer of a process

`driving_directions()` for one trip, in a new process, in milliseconds since
it began to open or to read the file: medians of five processes. *Cold* is a
file of which the system has nothing in memory, *warm* one it has whole there
(checked with `mincore()`).

| | Chile | Chile, cars alone | Argentina | Argentina, cars alone | Brazil | Brazil, cars alone |
|---|---:|---:|---:|---:|---:|---:|
| **Until the network is there** |  |  |  |  |  |  |
| Opened, cold | 5.5 | 5.5 | 5.8 | 6.4 | 9.0 | 7.0 |
| Opened, warm | 4.2 | 3.7 | 8.6 | 7.3 | 12 | 10 |
| Read whole, cold | 1,035 | 765 | 3,020 | 2,926 | 13,163 | 11,637 |
| Read whole, warm | 854 | 853 | 2,806 | 3,342 | 12,539 | 10,750 |
| Read whole, format 3, warm | 850 | 721 | 2,808 | 3,039 | 18,595 | 10,943 |
| **Until the first directions, a trip across the country** |  |  |  |  |  |  |
| Opened, cold | 673 | 634 | 1,291 | 1,544 | 5,673 | 2,954 |
| Opened, warm | 17 | 15 | 25 | 23 | 45 | 45 |
| Read whole, cold | 1,044 | 771 | 3,039 | 2,945 | 13,215 | 11,714 |
| Read whole, warm | 861 | 863 | 2,813 | 3,384 | 12,629 | 10,846 |
| **The same, a trip within 20 km** |  |  |  |  |  |  |
| Opened, cold | 230 | 192 | 107 | 99 | 573 | 128 |
| Opened, warm | 7 | 10 | 9 | 9 | 13 | 12 |

A trip across the country (495 km in Chile) passes by thousands of
edges that are all over the file, and with a cold file each is waited for
once. The trips after it cost what they do on a network in memory: over 1,000
random trips across Chile the median is 5.4 ms opened and 5.8 ms read whole,
with a warm file, and across Brazil 15 and 16. How long a cold file makes the first
trip wait depends on the disk and on who else uses it: the same trip across Brazil
took 5.7 s in the five processes of the table and 2.7 s in five others.

## Memory

The peak of the process in MB, with a warm file. *Resident* counts the pages of the file
that were used, which the system takes back when it needs room and reads
again if asked; *own* is the footprint without them, which it cannot
take back.

| | Chile | Chile, cars alone | Argentina | Argentina, cars alone | Brazil | Brazil, cars alone |
|---|---:|---:|---:|---:|---:|---:|
| **Opened**, resident (own) |  |  |  |  |  |  |
| 1 trip within 20 km | 38 (2) | 37 (2) | 20 (2) | 20 (2) | 21 (4) | 21 (4) |
| 1 trip across the country | 108 (3) | 103 (3) | 212 (4) | 208 (4) | 463 (6) | 461 (6) |
| 1,000 trips across the country | 511 (9) | 430 (9) | 1,235 (7) | 1,165 (7) | 4,702 (12) | 4,573 (12) |
| **Read whole**, own |  |  |  |  |  |  |
| 1 trip across the country | 747 | 682 | 1,827 | 1,702 | 7,652 | 7,329 |
| 1,000 trips across the country | 754 | 687 | 1,830 | 1,706 | 7,655 | 7,333 |
| 1 trip across the country, format 3 | 1,053 | 617 | 1,936 | 1,782 | 7,580 | 7,767 |

`peabiru verify`, the check of the whole file that opening leaves out, takes
1.8 s for Chile, 6.5 s for Argentina and 12.5 s for Brazil, with 3 to 6 MB of
its own.

## Cars alone, the same trips

The directions of 5,000 random trips were asked of the whole network and of
the one for cars alone, in Chile, in Argentina and in Helsinki (3,000 trips there), and of 1,000 in
Brazil, whose two files do not fit in memory together: every trip has the same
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
