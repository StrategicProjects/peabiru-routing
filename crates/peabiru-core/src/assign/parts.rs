//! An assignment worked out in parts, for the JavaScript package, whose
//! workers each hold a copy of the network: each worker works out a share
//! of the origins (method shortest) or of the destinations (method
//! frequency_share) and hands back what each of them loads, as bytes
//! ([`assign_demand_part`]); one of them then adds the shares up, in the
//! order of the origins or destinations, and makes the tables
//! ([`assign_demand_merge`]). The sums are those of a call in one piece,
//! added in the same order, so the tables are the same to the last bit
//! whatever the number of parts.

use super::strategy::{self, Ops, Outcome};
use super::{
    capacity, check_by_trip, check_limit, run_shortest, shortest_params, AssignMethod,
    AssignParams, DemandAssignment, OriginLoad, PairSums, Plan, Ride, Totals, TripRide,
};
use crate::street::StreetNetwork;
use crate::transit::matrix::{TransitData, TransitParams};
use crate::{RouteError, TransitLayer};

const MAGIC: &[u8; 4] = b"PBAD";
/// 2: the starts of the vehicles of frequency periods (the capacity).
const VERSION: u8 = 2;

/// The units of part `part` of `parts`: contiguous, the first ones one
/// larger when they do not divide evenly.
fn share(n: usize, part: usize, parts: usize) -> std::ops::Range<usize> {
    let (q, r) = (n / parts, n % parts);
    let start = part * q + part.min(r);
    start..start + q + usize::from(part < r)
}

fn method_code(m: AssignMethod) -> u8 {
    match m {
        AssignMethod::Shortest => 0,
        AssignMethod::FrequencyShare => 1,
    }
}

/// The checks of a call, its search parameters, its capacities and the
/// plan of its demand, as the call in one piece makes them.
fn setup(
    layer: &TransitLayer,
    origins: usize,
    destinations: usize,
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
) -> Result<(TransitParams, Option<capacity::Setup>, Plan), RouteError> {
    check_by_trip(p)?;
    check_limit(p)?;
    if p.capacity_limit {
        return Err(RouteError::Invalid(
            "capacity_limit: an assignment with the capacity as a limit follows every vehicle \
             from all the origins together and cannot be worked out in parts; work it out in \
             one piece"
                .into(),
        ));
    }
    let tp = match p.method {
        AssignMethod::Shortest => shortest_params(p)?,
        AssignMethod::FrequencyShare => strategy::strategy_params(p)?,
    };
    let cap = capacity::Setup::new(layer, p, &tp)?;
    let plan = Plan::new(origins, destinations, demand)?;
    Ok((tp, cap, plan))
}

/// Whether the parts carry when the vehicles of frequency periods are
/// boarded: with the capacity, method shortest.
fn spans(p: &AssignParams) -> bool {
    p.method == AssignMethod::Shortest && p.capacity.is_some()
}

fn n_units(p: &AssignParams, plan: &Plan) -> usize {
    match p.method {
        AssignMethod::Shortest => plan.origins.len(),
        AssignMethod::FrequencyShare => plan.dests.len(),
    }
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn len(&mut self, v: usize) {
        self.u32(v as u32);
    }
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    fn paths(&mut self, v: &[(u32, u32, f64)]) {
        self.len(v.len());
        for &(a, b, w) in v {
            self.u32(a);
            self.u32(b);
            self.f64(w);
        }
    }

    fn origin(&mut self, o: &OriginLoad) {
        self.len(o.pairs.len());
        for s in &o.pairs {
            for v in [s.row, s.assigned, s.direct, s.unassigned] {
                self.u32(v);
            }
            for v in [s.total, s.wait, s.street, s.ride, s.rides] {
                self.i64(v);
            }
        }
        self.len(o.rides.len());
        for r in &o.rides {
            self.u32(r.pattern);
            self.u32(r.board_pos);
            self.u32(r.alight_pos);
            self.i32(r.ride_time);
        }
        self.paths(&o.paths);
        self.len(o.trip_rides.len());
        for r in &o.trip_rides {
            for v in [r.pattern, r.trip, r.period, r.board_pos, r.alight_pos] {
                self.u32(v);
            }
        }
        self.paths(&o.trip_paths);
        self.len(o.trip_spans.len());
        for &(a, b) in &o.trip_spans {
            self.i32(a);
            self.i32(b);
        }
    }

    fn destination(&mut self, ops: &Ops, pairs: &[(u32, Outcome)]) {
        self.len(ops.segments.len());
        for &(seg, pattern, v, seconds) in &ops.segments {
            self.u32(seg);
            self.u32(pattern);
            self.f64(v);
            self.f64(seconds);
        }
        self.len(ops.boardings.len());
        for &(stop, pattern, v, first) in &ops.boardings {
            self.u32(stop);
            self.u32(pattern);
            self.f64(v);
            self.u8(u8::from(first));
        }
        self.len(ops.alightings.len());
        for &(stop, v) in &ops.alightings {
            self.u32(stop);
            self.f64(v);
        }
        self.len(pairs.len());
        for &(row, outcome) in pairs {
            self.u32(row);
            match outcome {
                Outcome::Unassigned => self.u8(0),
                Outcome::Direct => self.u8(1),
                Outcome::Assigned {
                    time,
                    wait,
                    walk,
                    rides,
                } => {
                    self.u8(2);
                    for v in [time, wait, walk, rides] {
                        self.f64(v);
                    }
                }
            }
        }
    }
}

struct Reader<'a>(&'a [u8]);

const DAMAGED: &str = "a part of an assignment that cannot be read";

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        if self.0.len() < N {
            return Err(DAMAGED.into());
        }
        let (a, b) = self.0.split_at(N);
        self.0 = b;
        Ok(a.try_into().expect("N bytes"))
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take::<1>()?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    /// A count of items of at least `size` bytes each, checked against the
    /// bytes left.
    fn len(&mut self, size: usize) -> Result<usize, String> {
        let n = self.u32()? as usize;
        if n.saturating_mul(size) > self.0.len() {
            return Err(DAMAGED.into());
        }
        Ok(n)
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take()?))
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.take()?))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_bits(u64::from_le_bytes(self.take()?)))
    }
    fn paths(&mut self, n_rides: usize) -> Result<Vec<(u32, u32, f64)>, String> {
        let n = self.len(16)?;
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            let (a, b, w) = (self.u32()?, self.u32()?, self.f64()?);
            if a > b || b as usize > n_rides {
                return Err(DAMAGED.into());
            }
            v.push((a, b, w));
        }
        Ok(v)
    }

    fn origin(&mut self) -> Result<OriginLoad, String> {
        let mut o = OriginLoad::default();
        let n = self.len(56)?;
        for _ in 0..n {
            o.pairs.push(PairSums {
                row: self.u32()?,
                assigned: self.u32()?,
                direct: self.u32()?,
                unassigned: self.u32()?,
                total: self.i64()?,
                wait: self.i64()?,
                street: self.i64()?,
                ride: self.i64()?,
                rides: self.i64()?,
            });
        }
        let n = self.len(16)?;
        for _ in 0..n {
            o.rides.push(Ride {
                pattern: self.u32()?,
                board_pos: self.u32()?,
                alight_pos: self.u32()?,
                ride_time: self.i32()?,
            });
        }
        o.paths = self.paths(o.rides.len())?;
        let n = self.len(20)?;
        for _ in 0..n {
            o.trip_rides.push(TripRide {
                pattern: self.u32()?,
                trip: self.u32()?,
                period: self.u32()?,
                board_pos: self.u32()?,
                alight_pos: self.u32()?,
            });
        }
        o.trip_paths = self.paths(o.trip_rides.len())?;
        let n = self.len(8)?;
        for _ in 0..n {
            o.trip_spans.push((self.i32()?, self.i32()?));
        }
        Ok(o)
    }

    #[allow(clippy::type_complexity)]
    fn destination(&mut self) -> Result<(Ops, Vec<(u32, Outcome)>), String> {
        let mut ops = Ops::default();
        let n = self.len(24)?;
        for _ in 0..n {
            ops.segments
                .push((self.u32()?, self.u32()?, self.f64()?, self.f64()?));
        }
        let n = self.len(17)?;
        for _ in 0..n {
            ops.boardings
                .push((self.u32()?, self.u32()?, self.f64()?, self.u8()? != 0));
        }
        let n = self.len(12)?;
        for _ in 0..n {
            ops.alightings.push((self.u32()?, self.f64()?));
        }
        let n = self.len(5)?;
        let mut pairs = Vec::with_capacity(n);
        for _ in 0..n {
            let row = self.u32()?;
            let outcome = match self.u8()? {
                0 => Outcome::Unassigned,
                1 => Outcome::Direct,
                2 => Outcome::Assigned {
                    time: self.f64()?,
                    wait: self.f64()?,
                    walk: self.f64()?,
                    rides: self.f64()?,
                },
                _ => return Err(DAMAGED.into()),
            };
            pairs.push((row, outcome));
        }
        Ok((ops, pairs))
    }
}

/// Whether the rides of an origin's load are of the network's patterns,
/// with the starts of their vehicles when they are wanted (`spans`).
fn fits(layer: &TransitLayer, o: &OriginLoad, n_pairs: usize, spans: bool) -> bool {
    let ride_ok = |p: u32, a: u32, b: u32| {
        layer
            .patterns
            .get(p as usize)
            .is_some_and(|pat| a < b && (b as usize) < pat.stops.len())
    };
    let n_spans = if spans { o.trip_rides.len() } else { 0 };
    o.trip_spans.len() == n_spans
        && o.pairs.iter().all(|s| (s.row as usize) < n_pairs)
        && o.rides
            .iter()
            .all(|r| ride_ok(r.pattern, r.board_pos, r.alight_pos))
        && o.trip_rides.iter().all(|r| {
            ride_ok(r.pattern, r.board_pos, r.alight_pos)
                && layer.patterns[r.pattern as usize]
                    .trips
                    .get(r.trip as usize)
                    .is_some_and(|t| {
                        r.period == super::NO_PERIOD || (r.period as usize) < t.frequencies.len()
                    })
        })
}

/// Part `part` of `parts` (from 0) of an assignment: the loads of its
/// share of the origins or destinations, as bytes for
/// [`assign_demand_merge`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn assign_demand_part(
    net: &StreetNetwork,
    layer: &TransitLayer,
    data: &TransitData,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
    part: usize,
    parts: usize,
) -> Result<Vec<u8>, RouteError> {
    if parts == 0 || part >= parts || parts > u32::MAX as usize {
        return Err(RouteError::Invalid(format!(
            "part {part} of {parts}: a part must be one of at least one"
        )));
    }
    let (tp, _, plan) = setup(layer, origins.len(), destinations.len(), demand, p)?;
    let n = n_units(p, &plan);
    let range = share(n, part, parts);
    let mut w = Writer::default();
    w.0.extend_from_slice(MAGIC);
    w.u8(VERSION);
    w.u8(method_code(p.method));
    w.u8(u8::from(p.by_trip));
    w.u8(u8::from(spans(p)));
    for v in [n, demand.len(), range.start, range.end] {
        w.len(v);
    }
    match p.method {
        AssignMethod::Shortest => run_shortest(
            net,
            layer,
            data,
            origins,
            destinations,
            demand,
            p,
            &tp,
            &plan,
            range,
            |o| {
                w.origin(&o);
                Ok(())
            },
        )?,
        AssignMethod::FrequencyShare => strategy::run(
            net,
            layer,
            data,
            origins,
            destinations,
            demand,
            p,
            &tp,
            &plan,
            range,
            |lines, r| {
                w.destination(&strategy::ops(lines, &r.load), &r.pairs);
                Ok(())
            },
        )?,
    }
    Ok(w.0)
}

/// The tables of an assignment from all its parts, in order: the same
/// arguments as each part was worked out with, and the bytes of the parts.
#[allow(clippy::too_many_arguments)]
pub(crate) fn assign_demand_merge(
    net: &StreetNetwork,
    layer: &TransitLayer,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
    parts: &[&[u8]],
) -> Result<DemandAssignment, RouteError> {
    let (tp, cap, plan) = setup(layer, origins.len(), destinations.len(), demand, p)?;
    let n = n_units(p, &plan);
    let mut totals = Totals::for_call(layer, demand.len(), p, cap);
    let mut outcomes = vec![Outcome::Unassigned; demand.len()];
    let bad = |m: &str| RouteError::Invalid(m.to_string());
    let other = "a part of another assignment";
    let mut next = 0usize;
    for bytes in parts {
        p.cancel.check()?;
        let mut r = Reader(bytes);
        let head = r.take::<4>().map_err(|m| bad(&m))?;
        let version = r.u8().map_err(|m| bad(&m))?;
        if &head != MAGIC || version != VERSION {
            return Err(bad(DAMAGED));
        }
        let (method, by_trip, with_spans) = (r.u8(), r.u8(), r.u8());
        let mut sizes = [0usize; 4];
        for s in &mut sizes {
            *s = r.u32().map_err(|m| bad(&m))? as usize;
        }
        let [units, rows, start, end] = sizes;
        if method != Ok(method_code(p.method))
            || by_trip != Ok(u8::from(p.by_trip))
            || with_spans != Ok(u8::from(spans(p)))
            || units != n
            || rows != demand.len()
        {
            return Err(bad(other));
        }
        if start != next || end < start || end > n {
            return Err(bad(
                "the parts of an assignment must be given all and in order",
            ));
        }
        for _ in start..end {
            match p.method {
                AssignMethod::Shortest => {
                    let o = r.origin().map_err(|m| bad(&m))?;
                    if !fits(layer, &o, demand.len(), spans(p)) {
                        return Err(bad(other));
                    }
                    totals.add(layer, &o);
                }
                AssignMethod::FrequencyShare => {
                    let (ops, pairs) = r.destination().map_err(|m| bad(&m))?;
                    strategy::apply(&mut totals, &ops).map_err(|m| bad(&m))?;
                    for (row, outcome) in pairs {
                        *outcomes.get_mut(row as usize).ok_or_else(|| bad(other))? = outcome;
                    }
                }
            }
        }
        if !r.0.is_empty() {
            return Err(bad(DAMAGED));
        }
        next = end;
    }
    if next != n {
        return Err(bad(
            "the parts of an assignment must be given all and in order",
        ));
    }
    if p.method == AssignMethod::FrequencyShare {
        totals.outcomes = Some(outcomes);
    }
    Ok(totals.tables(net, layer, demand, tp.time_window as usize))
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn the_shares_cover_the_units_in_order() {
        for n in 0..40 {
            for parts in 1..9 {
                let mut next = 0;
                for part in 0..parts {
                    let r = share(n, part, parts);
                    assert_eq!(r.start, next);
                    assert!(r.len() == n / parts || r.len() == n / parts + 1);
                    next = r.end;
                }
                assert_eq!(next, n);
            }
        }
    }
}
