# Benchmarks

How long peabiru takes, and how much memory it uses, next to the
packages people use for travel-time matrices from R and Python: r5r and
r5py, which run the same model as peabiru, and dodgr, cppRouting,
networkx, igraph and pandana, which route streets with models of their
own. Every number on this page is read from `site/data/benchmarks.csv`
in the repository, written by `bench/site/run.py`; the methodology, the
charts and the reasons why each package’s answers differ are on the
[benchmarks page of the main site](../../benchmarks.md).

The run was made in a container with a limited number of CPUs on a
shared server, so read the times as a comparison between packages within
one run; the date and the machine are listed below.

Measured on 2026-12-14, Intel(R) Xeon(R) CPU E5-2699 v4 @ 2.20GHz (8
cores, 31.3 GiB RAM), in a container limited to 4 CPUs and 10 GiB, load
average 1.64 when the run started; peabiru commit `581cac3`.

- **peabiru CLI**: peabiru 0.1.9
- **peabiru (R)**: peabiru 0.1.9 (core 0.1.9)
- **peabiru (Python)**: peabiru 0.1.9 (Python)
- **r5r**: r5r 2.5.0 (R5 7.6)
- **r5py**: r5py 1.1.7 (R5 7.5.1-r5py)
- **dodgr**: dodgr 0.5.0 (osmdata 0.4.1)
- **cppRouting**: cppRouting 3.2 (dodgr 0.5.0, osmdata 0.4.1)
- **networkx**: networkx 3.7 (pyrosm 0.29.0, osmnx 2.1.1)
- **igraph**: igraph 1.0.0 (pyrosm 0.29.0, osmnx 2.1.1, networkx 3.7)
- **pandana**: pandana 0.8 (pyrosm 0.29.0, osmnx 2.1.1, networkx 3.7)

## Summary

- **matrix, walk + transit**, Porto Alegre, 4 threads: peabiru (R) 7.05
  s and 304 MiB; 2 other packages 30.17 to 129.30 s (r5r, r5py).
- **matrix, walk**, Porto Alegre, 4 threads: peabiru (R) 0.33 s and 228
  MiB; 7 other packages 1.66 to 129.73 s (cppRouting, igraph, dodgr,
  pandana, r5r, r5py, networkx).

Only r5r and r5py compute the same matrices as peabiru (by car, peabiru
also counts the turn onto the destination’s street segment, up to 90
seconds, which r5r leaves out; by bicycle, it walks the parts of the
street segments at the two ends of a trip that a cyclist may not ride at
`max_lts`, which r5r rides); for the street packages the tables below
also show how far their answers are from peabiru’s.

## All tasks

![bench-poa-t4](figures/bench-poa-t4.svg)

bench-poa-t4

![bench-spo-t4](figures/bench-spo-t4.svg)

bench-spo-t4

![bench-poa-t1](figures/bench-poa-t1.svg)

bench-poa-t1

![bench-spo-t1](figures/bench-spo-t1.svg)

bench-spo-t1

### Porto Alegre, 4 threads

| task | package | seconds | peak MiB | pairs both | only peabiru | only package | median abs. diff. (min) | p90 abs. diff. (min) |
|:---|:---|:---|:---|:---|:---|:---|:---|:---|
| network build | peabiru (Python) | 2.675 |  |  |  |  |  |  |
| network build | peabiru CLI | 2.833 |  |  |  |  |  |  |
| network build | peabiru (R) | 2.910 |  |  |  |  |  |  |
| network build | networkx (1 thread) | 5.298 |  |  |  |  |  |  |
| network build | igraph (1 thread) | 5.345 |  |  |  |  |  |  |
| network build | pandana | 8.292 |  |  |  |  |  |  |
| network build | dodgr | 10.670 |  |  |  |  |  |  |
| network build | cppRouting | 14.448 |  |  |  |  |  |  |
| network build | r5py | 24.447 |  |  |  |  |  |  |
| network build | r5r | 28.745 |  |  |  |  |  |  |
| matrix, walk | peabiru (Python) | 0.237 | 261 | 788,682 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk | peabiru (R) | 0.330 | 228 | 788,682 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk | peabiru CLI | 0.945 | 142 |  |  |  |  |  |
| matrix, walk | cppRouting | 1.658 | 472 | 731,379 | 57,303 | 18,558 | 2.6 | 8.9 |
| matrix, walk | igraph (1 thread) | 8.089 | 616 | 784,468 | 4,214 | 32,593 | 1.4 | 4.1 |
| matrix, walk | dodgr | 11.178 | 473 | 731,351 | 57,331 | 18,554 | 2.6 | 8.9 |
| matrix, walk | pandana | 17.198 | 662 | 784,081 | 4,601 | 32,986 | 1.4 | 4.2 |
| matrix, walk | r5r | 17.635 | 2,167 | 788,682 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk | r5py | 77.903 | 2,022 | 788,674 | 8 | 10,446 | 0.0 | 0.0 |
| matrix, walk | networkx (1 thread) | 129.729 | 630 | 784,468 | 4,214 | 32,593 | 1.4 | 4.1 |
| matrix, bicycle | peabiru (R) | 0.407 | 290 | 1,448,691 | 0 | 0 | 0.0 | 0.0 |
| matrix, bicycle | peabiru (Python) | 0.421 | 333 | 1,448,691 | 0 | 0 | 0.0 | 0.0 |
| matrix, bicycle | peabiru CLI | 0.523 | 169 |  |  |  |  |  |
| matrix, bicycle | cppRouting | 1.605 | 472 | 1,448,691 | 0 | 56,836 | 16.5 | 30.2 |
| matrix, bicycle | igraph (1 thread) | 6.537 | 667 | 1,448,691 | 0 | 56,838 | 17.4 | 33.9 |
| matrix, bicycle | dodgr | 10.483 | 472 | 1,448,691 | 0 | 56,836 | 16.4 | 30.2 |
| matrix, bicycle | pandana | 21.439 | 676 | 1,448,691 | 0 | 56,838 | 17.4 | 33.9 |
| matrix, bicycle | r5r | 30.290 | 2,553 | 1,448,691 | 0 | 2,976 | 0.0 | 2.0 |
| matrix, bicycle | r5py | 180.601 | 1,487 | 1,448,690 | 1 | 6,292 | 0.0 | 2.0 |
| matrix, bicycle | networkx (1 thread) | 192.657 | 711 | 1,448,691 | 0 | 56,838 | 17.4 | 33.9 |
| matrix, car | peabiru (Python) | 0.508 | 340 | 1,483,605 | 0 | 0 | 0.0 | 0.0 |
| matrix, car | peabiru (R) | 0.523 | 300 | 1,483,605 | 0 | 0 | 0.0 | 0.0 |
| matrix, car | cppRouting | 0.834 | 472 | 1,471,459 | 12,146 | 21,834 | 2.1 | 5.6 |
| matrix, car | peabiru CLI | 2.160 | 182 |  |  |  |  |  |
| matrix, car | igraph (1 thread) | 2.472 | 625 | 1,483,605 | 0 | 21,924 | 5.2 | 9.2 |
| matrix, car | dodgr | 9.082 | 473 | 1,471,459 | 12,146 | 21,834 | 2.1 | 5.6 |
| matrix, car | pandana | 11.179 | 621 | 1,483,605 | 0 | 21,924 | 5.2 | 9.2 |
| matrix, car | r5r | 30.581 | 2,036 | 1,483,605 | 0 | 0 | 0.0 | 1.0 |
| matrix, car | networkx (1 thread) | 98.326 | 634 | 1,483,605 | 0 | 21,924 | 5.2 | 9.2 |
| matrix, car | r5py | 186.458 | 1,422 | 1,483,605 | 0 | 0 | 0.0 | 1.0 |
| matrix, walk + transit | peabiru CLI | 5.241 | 160 |  |  |  |  |  |
| matrix, walk + transit | peabiru (Python) | 5.896 | 345 | 1,473,547 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk + transit | peabiru (R) | 7.052 | 304 | 1,473,547 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk + transit | r5r | 30.171 | 1,965 | 1,473,547 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk + transit | r5py | 129.301 | 1,471 | 1,473,526 | 21 | 260 | 0.0 | 0.0 |
| accessibility, walk + transit | peabiru (Python) | 3.057 | 200 |  |  |  |  |  |
| accessibility, walk + transit | peabiru CLI | 3.149 | 84 |  |  |  |  |  |
| accessibility, walk + transit | peabiru (R) | 3.532 | 158 |  |  |  |  |  |
| accessibility, walk + transit | r5r | 15.700 | 1,364 |  |  |  |  |  |
| expanded, walk + transit (50 origins) | peabiru (Python) | 1.135 | 504 |  |  |  |  |  |
| expanded, walk + transit (50 origins) | peabiru (R) | 1.482 | 501 |  |  |  |  |  |
| expanded, walk + transit (50 origins) | peabiru CLI | 2.048 | 143 |  |  |  |  |  |
| expanded, walk + transit (50 origins) | r5r | 4.957 | 3,105 |  |  |  |  |  |

### São Paulo, 4 threads

| task | package | seconds | peak MiB | pairs both | only peabiru | only package | median abs. diff. (min) | p90 abs. diff. (min) |
|:---|:---|:---|:---|:---|:---|:---|:---|:---|
| network build | peabiru CLI | 0.343 |  |  |  |  |  |  |
| network build | peabiru (Python) | 0.355 |  |  |  |  |  |  |
| network build | peabiru (R) | 0.412 |  |  |  |  |  |  |
| network build | igraph (1 thread) | 2.606 |  |  |  |  |  |  |
| network build | networkx (1 thread) | 2.856 |  |  |  |  |  |  |
| network build | pandana | 3.005 |  |  |  |  |  |  |
| network build | dodgr | 5.151 |  |  |  |  |  |  |
| network build | cppRouting | 6.497 |  |  |  |  |  |  |
| network build | r5py | 10.623 |  |  |  |  |  |  |
| network build | r5r | 14.605 |  |  |  |  |  |  |
| matrix, walk | peabiru (Python) | 0.059 | 137 | 103,011 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk | peabiru (R) | 0.076 | 108 | 103,011 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk | peabiru CLI | 0.215 | 26 |  |  |  |  |  |
| matrix, walk | cppRouting | 0.309 | 304 | 99,897 | 3,114 | 10 | 4.2 | 11.4 |
| matrix, walk | igraph (1 thread) | 0.576 | 409 | 102,995 | 16 | 228 | 1.3 | 3.2 |
| matrix, walk | pandana | 1.006 | 402 | 102,991 | 20 | 226 | 1.2 | 3.1 |
| matrix, walk | dodgr | 1.664 | 306 | 99,900 | 3,111 | 10 | 4.2 | 11.4 |
| matrix, walk | r5r | 2.638 | 1,647 | 103,011 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk | r5py | 14.282 | 814 | 103,011 | 0 | 102 | 0.0 | 0.0 |
| matrix, walk | networkx (1 thread) | 22.616 | 406 | 102,995 | 16 | 228 | 1.3 | 3.2 |
| matrix, bicycle | peabiru (Python) | 0.049 | 137 | 104,329 | 0 | 0 | 0.0 | 0.0 |
| matrix, bicycle | peabiru (R) | 0.063 | 112 | 104,329 | 0 | 0 | 0.0 | 0.0 |
| matrix, bicycle | peabiru CLI | 0.155 | 26 |  |  |  |  |  |
| matrix, bicycle | cppRouting | 0.274 | 318 | 104,329 | 0 | 0 | 15.6 | 28.1 |
| matrix, bicycle | igraph (1 thread) | 0.407 | 402 | 104,329 | 0 | 0 | 15.6 | 29.0 |
| matrix, bicycle | pandana | 1.067 | 391 | 104,329 | 0 | 0 | 15.5 | 28.9 |
| matrix, bicycle | dodgr | 1.227 | 317 | 104,329 | 0 | 0 | 15.6 | 28.1 |
| matrix, bicycle | r5r | 2.859 | 1,350 | 104,329 | 0 | 0 | 0.0 | 2.0 |
| matrix, bicycle | networkx (1 thread) | 14.407 | 404 | 104,329 | 0 | 0 | 15.6 | 29.0 |
| matrix, bicycle | r5py | 25.062 | 1,008 | 104,329 | 0 | 0 | 0.0 | 2.0 |
| matrix, car | peabiru (Python) | 0.052 | 140 | 104,329 | 0 | 0 | 0.0 | 0.0 |
| matrix, car | peabiru (R) | 0.109 | 109 | 104,329 | 0 | 0 | 0.0 | 0.0 |
| matrix, car | peabiru CLI | 0.154 | 24 |  |  |  |  |  |
| matrix, car | cppRouting | 0.198 | 309 | 98,613 | 5,716 | 0 | 2.0 | 5.5 |
| matrix, car | igraph (1 thread) | 0.283 | 382 | 104,329 | 0 | 0 | 4.6 | 7.4 |
| matrix, car | pandana | 0.598 | 383 | 104,329 | 0 | 0 | 4.6 | 7.4 |
| matrix, car | dodgr | 1.069 | 308 | 98,613 | 5,716 | 0 | 2.0 | 5.5 |
| matrix, car | r5r | 2.004 | 1,095 | 104,329 | 0 | 0 | 0.0 | 1.0 |
| matrix, car | networkx (1 thread) | 10.068 | 385 | 104,329 | 0 | 0 | 4.6 | 7.4 |
| matrix, car | r5py | 20.324 | 845 | 104,329 | 0 | 0 | 0.0 | 1.0 |
| matrix, walk + transit | peabiru CLI | 1.407 | 26 |  |  |  |  |  |
| matrix, walk + transit | peabiru (Python) | 1.865 | 137 | 104,321 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk + transit | peabiru (R) | 1.931 | 110 | 104,321 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk + transit | r5r | 9.625 | 1,071 | 104,321 | 0 | 0 | 0.0 | 0.0 |
| matrix, walk + transit | r5py | 47.123 | 822 | 104,320 | 1 | 2 | 0.0 | 1.0 |
| accessibility, walk + transit | peabiru (Python) | 0.894 | 128 |  |  |  |  |  |
| accessibility, walk + transit | peabiru CLI | 0.932 | 21 |  |  |  |  |  |
| accessibility, walk + transit | peabiru (R) | 0.990 | 97 |  |  |  |  |  |
| accessibility, walk + transit | r5r | 6.451 | 806 |  |  |  |  |  |
| expanded, walk + transit (50 origins) | peabiru (Python) | 0.962 | 478 |  |  |  |  |  |
| expanded, walk + transit (50 origins) | peabiru CLI | 1.957 | 118 |  |  |  |  |  |
| expanded, walk + transit (50 origins) | peabiru (R) | 2.021 | 513 |  |  |  |  |  |
| expanded, walk + transit (50 origins) | r5r | 5.223 | 4,078 |  |  |  |  |  |

The difference columns compare each package’s matrix with peabiru’s over
the same origins; they are empty for results files written before the
other packages were added, and for tasks that are not travel-time
matrices.

## Reproducing

``` sh
# from the repository root, in a container (Docker; nothing installed on the host)
bench/docker/run.sh --out /tmp/peabiru-bench
# or with the packages installed locally; r5r needs a JDK 21
python3 bench/site/run.py --out /tmp/peabiru-bench   # benchmarks.{json,csv}
python3 bench/site/charts.py /tmp/peabiru-bench --preview /tmp/peabiru-site
```
