# Facility location

`locate_facilities` chooses where to open facilities, and
`floating_catchment` compares supply with demand around each place. They
are what `locate_facilities()` and `floating_catchment()` (in JavaScript,
`locateFacilities()` and `floatingCatchment()`) compute in the packages,
and they are peabiru's own functions.

Both work on a `CostTable`: the minutes from each demand point (row) to
each site (column), a pair that is absent being unreachable. They never
look at how the table was computed, so the travel times can come from a
street matrix, a public transport matrix, or anything else:

- `CostTable::from_minutes(n_demand, n_sites, minutes)` takes the whole
  minutes of a matrix of this crate, `None` for an unreachable pair: the
  slice `StreetMatrix::as_slice()` gives when the demand points are the
  origins and the sites the destinations, or a `TransitMatrix` computed for
  one percentile;
- `CostTable::from_pairs(n_demand, n_sites, demand, site, minutes)` takes
  the reachable pairs one by one, and `CostTable::from_dense` a full matrix
  of `f64` (NaN or infinite: unreachable).

## The four models

`locate_facilities(&costs, &demand, &params)` takes the weight of each
demand point (residents, pupils, patients) and a `LocationParams`:

| `LocationModel` | question | objective |
|---|---|---|
| `MaxCover` | with `n_facilities` new facilities, how much demand can be within `cutoff` minutes of one? | demand covered (to maximise) |
| `SetCover` | how few facilities put every demand point within `cutoff` minutes? | number of new sites |
| `PMedian` | where do `n_facilities` facilities make the average trip shortest? | demand-weighted minutes to the nearest facility |
| `PCenter` | where do they make the worst trip shortest? | minutes of the demand point farthest from its nearest facility |

A demand point is *covered* by a site at most `cutoff` minutes away (the
cutoff included). The sites listed in `existing` (column indices) are
already open and count first: only the demand they leave uncovered, or the
travel time they leave, drives the choice, and they are never closed or
moved. Every other site of the table is a candidate.

The `LocationSolution` holds what a caller needs to draw a map:

- `sites`, the new sites ordered by what each adds, with `marginal` (demand
  newly covered, or by how much the objective falls) and `cumulative`
  (demand covered so far, existing facilities included, or the objective so
  far);
- `potential`, per site, what it would add as the only new facility: for
  the covering models, the demand not covered by the existing facilities
  that it would cover alone;
- `assigned_site` and `assigned_minutes`, per demand point, the nearest
  open facility;
- `objective_before` (existing facilities only), `objective_greedy` and
  `objective`; `covered_before` and `covered` for the covering models;
- `upper_bound`, for `MaxCover`: a ceiling on the demand that any choice of
  `n_facilities` sites can cover (see below);
- `unservable` and `unservable_demand`: the demand points with weight that
  no site of the table can serve (within the cutoff, or at all for
  `PMedian` and `PCenter`), which are left out of the objectives.

## How the models are solved

By heuristics, with no integer programming solver and no dependency:

1. **Greedy construction.** Sites are opened one at a time, each the one
   that improves the objective most given the ones already open. For
   maximal covering the candidates are kept in a queue with their last
   known gain, which can only fall as sites open, and only the top of the
   queue is recomputed. The greedy solution covers at least 63% (1 - 1/e)
   of the most that any choice of `n_facilities` sites could cover of the
   demand the existing facilities leave uncovered (Nemhauser, Wolsey and
   Fisher, 1978).
2. **Vertex substitution** (`swap`, on by default; Teitz and Bart, 1968).
   An open new site is swapped for a closed candidate while that improves
   the objective, taking the best swap of all at each step, and each swap
   accepted is confirmed by recomputing the objective. The result is never
   worse than the greedy one.

Details by model:

- `SetCover` opens the site that covers the most demand points not yet
  covered until every point some site can cover is covered, then drops the
  sites the others make redundant, the last chosen first.
- `PCenter` compares the largest travel time and, on ties, the
  demand-weighted sum, in the greedy step and in the swaps.
- In `SetCover` and `PCenter` a point with weight 0 is not demand, and the
  others count the same whatever their weight.
- In `PMedian` and `PCenter`, a demand point that reaches no open facility
  is charged `unreachable_time` minutes (by default twice the longest time
  of the table), so that serving a point always beats shortening the trip
  of another.
- `MaxCover` stops when the best site left would cover nothing (or less
  than `min_gain`), and the travel-time models when no site improves the
  objective: fewer than `n_facilities` sites may come back.

The solutions are good and reproducible, not proven optimal. Ties go to the
lowest site index; the candidates are evaluated in parallel only where each
one's value is computed on its own, and every sum is taken in a fixed
order, so the result does not depend on `n_threads`. The call's
`CancelToken` is checked between candidates. A greedy round and a pass of
swaps of the travel-time models cost one pass over the demand points per
candidate.

The crate's tests compare the heuristics with an exhaustive search on 300
random instances of up to 12 sites and 3 new facilities: the greedy bound
holds, the improvement is never worse than greedy, and one new facility is
always optimal.

## How close to the best possible

`LocationSolution::upper_bound` answers the question for maximal covering without solving
anything else: no choice of `n_facilities` sites can cover more demand than it,
so the optimum lies between `covered` and `upper_bound`, and
`covered / upper_bound` is a floor on the share of the optimum that the
solution reaches. The bound comes from the shape of the problem: the demand
covered by any set of sites, plus the `n_facilities` largest gains of the sites
outside it, is at least what the best set covers. It is taken twice, at the
existing facilities alone and at the solution, and the smaller of the two is
reported (never more than the demand some site can cover). When the two
numbers are equal the solution is proven optimal; when they are not, the
solution may still be optimal, as in the example below, where the bound is
46,273 residents and the optimum 46,217: the bound is a ceiling, not the
optimum itself.

## The whole curve in one call

How much would a third school add, or a fourth? With `swap = false` the
sites of maximal covering are nested: the first `k` entries of `sites` are the
answer for `k` facilities. Asking for as many facilities as there are
candidates therefore gives the demand covered for every number of
facilities (`min_gain` stops the list where a site no longer pays).
With swaps the sites for one number of facilities need not include those
for a smaller number, so the curve is then one call per number. The curves
of several areas, stored like this, are what it takes to share a budget of
facilities among them: `allocate_budget` takes one `BudgetGroup` per area
(its gains, the demand covered before and its total demand) and gives each
facility to the area where it adds most (`BudgetCriterion::Utilitarian`,
the most demand covered for every budget; Fox, 1966) or to the area with
the lowest share covered (`BudgetCriterion::Maximin`, the highest lowest
share for every budget). The difference between the two is the price of
fairness (Bertsimas, Farias and Trichakis, 2011).

`allocate_budget_with` takes `BudgetRules` besides: a weight per area
(`Utilitarian` multiplies the gains of the area by it, and still gives the
largest weighted sum for every budget; `Maximin` divides the share covered
by it), a priority tier per area (the lowest first: a facility only goes to
an area when no area of a lower tier has one left that adds anything) and
whether each area may receive facilities at all. The gains, the demand
covered and the lowest share of the result are never weighted and take in
every area, so runs with and without the rules compare directly, and
`BudgetAllocation::priority` has the order in which the areas got their
first facility.

## Facilities with a capacity

`LocationParams::capacity` (one value per site of the table, existing
facilities included) makes `MaxCover` the capacitated maximal covering
(Current and Storbeck, 1988): a facility serves at most its capacity of the
demand within the cutoff, a candidate may open more than once (`sites`
then repeats it), and `n_facilities` counts facilities and may exceed the
number of candidates. Facilities open one at a time, each where it would
serve the most demand not yet served, the nearest demand points first; a
point may be served in part or by more than one facility, and
`LocationSolution::served` holds the demand of each point that is served
and `flows` who serves whom (demand point, site, demand served).
The existing facilities serve first, each pair of facility and demand
point in the order of their travel times. `swap` has no effect, and
`upper_bound` is a ceiling on what any choice of `n_facilities` facilities
could serve, given what the existing ones serve. The value of a site only
falls as facilities open, so the same queue as in the uncapacitated model
applies.

## Partial set covering

`LocationParams::coverage` (default 1) makes `SetCover` stop at a share of
the total demand, what the existing facilities cover included. Below 1 the
sites are chosen by the demand each newly covers, so the weights count, and
the redundant sites are dropped while the rest still reach the target. When
the target cannot be reached, all the demand that can be covered is.

## Costs other than minutes

A `CostTable` may hold any cost that is not negative, such as a distance in
metres where the service standard is a distance: `cutoff`,
`unreachable_time` and `assigned_minutes` are then in that unit.
`distance_pairs` gives the pairs of two sets of points at most so many
metres apart in a straight line, in the form `CostTable::from_pairs` takes;
it looks only at the points near each one, so large sets with a short
distance are quick.

## Floating catchment area

`floating_catchment(&costs, &demand, &supply, &params)` computes the
two-step floating catchment area (Luo and Wang, 2003): each facility's
supply is divided by the demand within its catchment, and each demand point
adds up the ratios of the facilities within its catchment. The
`FloatingCatchment` holds the `index` per demand point (supply per unit of
demand), and per facility its `ratio` and `catchment_demand`; the sum of
demand times index equals the total supply less `unreached_supply`, the
supply of the facilities whose catchment holds no demand.

With `DecayFunction::Step` (the default) a pair counts in full up to
`cutoff` minutes and not at all beyond. Any other `DecayFunction` gives the
enhanced form (Luo and Qi, 2009), in which nearer pairs weigh more, in both
steps: the weights are those of [accessibility](accessibility.md), computed
from the minutes of the table, and every pair of the table counts with its
weight, so the table should reach as far as the weights matter. The weight
falls continuously with travel time, where Luo and Qi used a few
travel-time zones.

## Example

Two new schools on the sample network, so that the most residents are
within a 12-minute walk of a school, and schools per resident within a
20-minute walk:

```rust,ignore
{{#include ../../../crates/peabiru-core/examples/facility_location.rs}}
```

```text
covered today: 37876 of 46273 residents; greedy: 46040; after 1 swap(s): 46217
site 1: 89a8100c03bffff (+5658 residents, 43534 so far)
site 2: 89a8100c383ffff (+2683 residents, 46217 so far)
largest potential: 89a8100c033ffff (5764 residents)
89a8100c00fffff: 0.45 schools per 10,000 residents; shared out in all: 7.0 schools
```

On the command line, the same is `peabiru locate` and `peabiru catchment`
(on a network, or on a table with `--travel-times`), `peabiru distance`
and `peabiru allocate` (see [The command line](cli.md)).

## References

- Bertsimas, D., Farias, V. F. and Trichakis, N. (2011). The price of
  fairness. *Operations Research*, 59(1), 17-31.
  [doi:10.1287/opre.1100.0865](https://doi.org/10.1287/opre.1100.0865)
- Church, R. and ReVelle, C. (1974). The maximal covering location problem.
  *Papers of the Regional Science Association*, 32, 101-118.
  [doi:10.1007/BF01942293](https://doi.org/10.1007/BF01942293)
- Current, J. R. and Storbeck, J. E. (1988). Capacitated covering models.
  *Environment and Planning B: Planning and Design*, 15(2), 153-163.
  [doi:10.1068/b150153](https://doi.org/10.1068/b150153)
- Fox, B. (1966). Discrete optimization via marginal analysis. *Management
  Science*, 13(3), 210-216.
  [doi:10.1287/mnsc.13.3.210](https://doi.org/10.1287/mnsc.13.3.210)
- Hakimi, S. L. (1964). Optimum locations of switching centers and the
  absolute centers and medians of a graph. *Operations Research*, 12(3),
  450-459. [doi:10.1287/opre.12.3.450](https://doi.org/10.1287/opre.12.3.450)
- Luo, W. and Qi, Y. (2009). An enhanced two-step floating catchment area
  (E2SFCA) method for measuring spatial accessibility to primary care
  physicians. *Health & Place*, 15(4), 1100-1107.
  [doi:10.1016/j.healthplace.2009.06.002](https://doi.org/10.1016/j.healthplace.2009.06.002)
- Luo, W. and Wang, F. (2003). Measures of spatial accessibility to health
  care in a GIS environment: synthesis and a case study in the Chicago
  region. *Environment and Planning B: Planning and Design*, 30(6), 865-884.
  [doi:10.1068/b29120](https://doi.org/10.1068/b29120)
- Nemhauser, G. L., Wolsey, L. A. and Fisher, M. L. (1978). An analysis of
  approximations for maximizing submodular set functions - I. *Mathematical
  Programming*, 14, 265-294.
  [doi:10.1007/BF01588971](https://doi.org/10.1007/BF01588971)
- Teitz, M. B. and Bart, P. (1968). Heuristic methods for estimating the
  generalized vertex median of a weighted graph. *Operations Research*,
  16(5), 955-961. [doi:10.1287/opre.16.5.955](https://doi.org/10.1287/opre.16.5.955)
- Toregas, C., Swain, R., ReVelle, C. and Bergman, L. (1971). The location
  of emergency service facilities. *Operations Research*, 19(6), 1363-1373.
  [doi:10.1287/opre.19.6.1363](https://doi.org/10.1287/opre.19.6.1363)
