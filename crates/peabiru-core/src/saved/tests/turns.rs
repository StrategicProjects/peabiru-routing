//! The turn restrictions of a saved network, which are in two lists and in
//! marks of the edges: a file in which these do not agree is refused.

use super::*;
use crate::flat::tests::At;
use crate::street::cuts_tests::cut_town;
use crate::street::flags::RESTRICTION_START;
use crate::street::link::find_split;
use crate::street::p2p::tests::restricted_grid;
use crate::street::p2p::{Req, Router};
use crate::street::StreetNetwork;
use std::collections::BTreeMap;

/// A network of these streets alone, and points on them.
fn town(street: StreetNetwork, n_points: usize) -> (Network, Vec<(f64, f64)>) {
    let mut rng = Rng(5);
    let point = |_| (0.006 * rng.unit(), 0.006 * rng.unit());
    let points = (0..n_points).map(point).collect();
    (Network::new(street, TransitLayer::default()), points)
}

/// The network in each of the four formats.
fn in_every_format(net: &Network) -> [Vec<u8>; 4] {
    let (mut named, mut car) = (again(net), again(net));
    let mut names = crate::street::names::NamesBuilder::default();
    for _ in 0..net.street().pair_from.len() {
        let r = names.record(&[("name", "Praça")], (0, 0));
        names.push(r);
    }
    named.edit_streets(|s| s.names = Some(names.finish()));
    car.make_car_hierarchy(1, &crate::CancelToken::new(), |_, _| ());
    let all = [
        net.to_bytes(),
        named.to_bytes(),
        car.to_bytes(),
        car.to_mappable_bytes(),
    ];
    for (format, bytes) in (1..).zip(&all) {
        assert_eq!(bytes[8], format);
    }
    all
}

fn again(net: &Network) -> Network {
    Network::new(net.street().clone(), TransitLayer::default())
}

fn edges_with_restrictions(net: &Network) -> Vec<u32> {
    net.street()
        .restrictions
        .iter()
        .map(|r| r.from_edge)
        .collect()
}

/// The seconds of the car trips between all of the points, and of those
/// searched backwards, from where they end, to every junction on the way.
type Trips = (Vec<Option<i32>>, Vec<BTreeMap<u32, i32>>);

fn trips(net: &Network, pts: &[(f64, f64)]) -> Trips {
    let p = ItineraryParams {
        mode: Mode::Car,
        n_threads: 1,
        ..ItineraryParams::default()
    };
    let pairs = pts.iter().flat_map(|&a| pts.iter().map(move |&b| (a, b)));
    let (from, to): (Vec<_>, Vec<_>) = pairs.unzip();
    let there = crate::detailed_itineraries(net, &from, &to, &p).unwrap();
    let first = |t: &Vec<crate::Itinerary>| t.first().map(|t| t.total_duration_s);
    let back = |&(lat, lon): &(f64, f64)| {
        let split = find_split(net.street(), lat, lon, Mode::Car, &mut Vec::new()).unwrap();
        let mut search = Router::new(net.street(), Mode::Car, Req::new(3.6, 12.0, 2), true);
        search.time_limit = 3600;
        search.via_choices = Some(Vec::new());
        assert!(search.set_egress_origin(split));
        search.route();
        let mut fastest = BTreeMap::new();
        for s in &search.states {
            let seconds: &mut i32 = fastest.entry(s.vertex).or_insert(s.dur);
            *seconds = s.dur.min(*seconds);
        }
        fastest
    };
    (
        there.iter().map(first).collect(),
        pts.iter().map(back).collect(),
    )
}

/// What reading whole and `verify` say of a file, which is the same.
fn said(bytes: &[u8]) -> Result<Network, String> {
    let whole = Network::from_bytes(bytes).map_err(|e| e.to_string());
    let open = Network::open_bytes(At::new(bytes, 0)).and_then(|open| open.verify());
    let open = open.map_err(|e| e.to_string());
    assert_eq!(whole.as_ref().map(|_| ()).map_err(String::clone), open);
    whole
}

/// An edge that a restriction starts on without the mark of it: a car made
/// the turn, as searches look at the marks first.
#[test]
fn a_restriction_whose_edge_is_not_marked_is_refused() {
    let (net, pts) = town(restricted_grid(3), 10);
    let right = trips(&net, &pts);
    let mut edges = edges_with_restrictions(&net);
    edges.sort_unstable();
    edges.dedup();
    assert!(edges.len() > 20);
    let without = |gone: &[u32]| {
        let mut bad = again(&net);
        bad.edit_streets(|s| {
            for &e in gone {
                assert_ne!(s.edge_flags[e as usize] & RESTRICTION_START, 0);
                s.edge_flags.own()[e as usize] &= !RESTRICTION_START;
            }
        });
        bad
    };
    let faster = trips(&without(&edges), &pts).0;
    let faster = faster.iter().zip(&right.0).filter(|(got, r)| got < r);
    assert!(faster.count() > 10);
    for gone in [&edges[..], &edges[..1], &edges[edges.len() - 1..]] {
        for bytes in in_every_format(&without(gone)) {
            let e = said(&bytes).map(|_| ()).unwrap_err();
            let what = "starts on edge";
            assert!(e.contains(what) && e.contains("not marked so"), "{e}");
        }
    }
}

/// Files of peabiru 0.1.10 have marks on edges that no restriction starts on
/// (both parts of a street that a stop cut kept it) and restrictions from an
/// edge that no longer ends where the next one starts: they are read, and
/// neither changes a trip.
#[test]
fn what_earlier_cuts_left_is_read_and_changes_nothing() {
    let (net, pts) = town(restricted_grid(3), 10);
    let right = trips(&net, &pts);
    let mut more = again(&net);
    more.edit_streets(|s| {
        let all = s.edge_flags.own().iter_mut();
        all.for_each(|flags| *flags |= RESTRICTION_START);
        let apart = (0..s.n_edges()).find(|&e| s.edge_from(e) != s.edge_to(0));
        let apart = TurnRestriction {
            relation: 1 << 40,
            only: false,
            from_edge: 0,
            via_edges: Vec::new(),
            to_edge: apart.unwrap() as u32,
        };
        s.restrictions.push(apart.rule());
        s.reverse_restrictions.push(apart.rule());
        s.restriction_starts = s.restrictions.starts().into();
    });
    for bytes in in_every_format(&more) {
        assert_eq!(trips(&said(&bytes).unwrap(), &pts), right);
    }
}

/// The restrictions of reverse searches are those of the others.
#[test]
fn restrictions_of_reverse_searches_that_are_others_are_refused() {
    for street in [restricted_grid(3), cut_town(4)] {
        let (net, _) = town(street, 0);
        in_every_format(&net).iter().for_each(|b| {
            said(b).unwrap();
        });
        let lists = || {
            (
                &net.street().restrictions,
                &net.street().reverse_restrictions,
            )
        };
        let (all, reverse) = lists();
        let rules = |list: &crate::street::restrictions::Restrictions| -> Vec<TurnRestriction> {
            let own = |r: crate::street::restrictions::Rule| TurnRestriction {
                relation: r.relation,
                only: r.only,
                from_edge: r.from_edge,
                via_edges: r.via_edges.to_vec(),
                to_edge: r.to_edge,
            };
            list.iter().map(own).collect()
        };
        let (all, reverse) = (rules(all), rules(reverse));
        let only = all.iter().find(|r| r.only && !r.via_edges.is_empty());
        let only = only.expect("an only_ restriction by a way");
        let no = all.iter().find(|r| !r.only).unwrap();
        let of = |r: &TurnRestriction| reverse.iter().position(|x| x.relation == r.relation);
        let (of_only, of_no) = (of(only).unwrap(), of(no).unwrap());
        let refuses = |change: &dyn Fn(&mut Vec<TurnRestriction>)| {
            let mut list = reverse.clone();
            change(&mut list);
            assert_ne!(list, reverse);
            let mut bad = again(&net);
            bad.edit_streets(|s| {
                s.reverse_restrictions = Default::default();
                list.iter()
                    .for_each(|r| s.reverse_restrictions.push(r.rule()));
            });
            for bytes in in_every_format(&bad) {
                let e = said(&bytes).map(|_| ()).unwrap_err();
                assert!(e.contains("those of reverse searches"), "{e}");
            }
        };
        refuses(&|list| list.clear());
        refuses(&|list| list.push(no.clone()));
        refuses(&|list| list.reverse());
        // one that forbids a turn: gone, twice, another turn, the only one
        refuses(&|list| drop(list.remove(of_no)));
        refuses(&|list| list.insert(of_no, no.clone()));
        refuses(&|list| list[of_no].to_edge ^= 1);
        refuses(&|list| list[of_no].from_edge ^= 1);
        refuses(&|list| list[of_no].via_edges.push(no.to_edge));
        refuses(&|list| list[of_no].only = true);
        // one that stands for an `only_` restriction: of another, from
        // another edge, by another, past its end, onto the way it leaves
        refuses(&|list| list[of_only].relation += 1_000);
        refuses(&|list| list[of_only].from_edge ^= 1);
        refuses(&|list| list[of_only].only = true);
        refuses(&|list| list[of_only].via_edges = vec![only.via_edges[0] ^ 1]);
        refuses(&|list| list[of_only].via_edges = [&only.via_edges[..], &[only.to_edge]].concat());
        refuses(&|list| {
            list[of_only].via_edges.clear();
            list[of_only].to_edge = only.via_edges[0];
        });
        refuses(&|list| {
            list[of_only].via_edges.clone_from(&only.via_edges);
            list[of_only].to_edge = only.to_edge;
        });
    }
}

/// Where the numbers of the two lists of restrictions are in a file.
fn words_of_restrictions(bytes: &[u8]) -> Vec<usize> {
    let all = sections(bytes);
    let body = all.iter().find(|s| s.0 == "RULE" || s.0 == "TURN").unwrap();
    let (mut at, offset) = (body.1.start, if body.0 == "RULE" { 8 } else { 4 });
    let mut words = Vec::new();
    for size in [8, 1, 4, 4, offset, 4, 8, 1, 4, 4, offset, 4] {
        let n = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize;
        words.extend((at + 8..at + 8 + size * n).step_by(4));
        at += 8 + (size * n).next_multiple_of(8);
    }
    words
}

/// Two or three numbers of the restrictions changed at once, each in one place
/// or in all, and in some files the mark of an edge, with the checksum of what is then there: each
/// file is refused or read, and every car trip on what is read ends, without
/// a panic. (`PEABIRU_SAVED_TRIES=100000` tries as many.)
#[test]
fn damaged_restrictions_are_refused_or_harmless() {
    let tries = std::env::var("PEABIRU_SAVED_TRIES").ok();
    let tries: usize = tries.map_or(6_000, |n| n.parse().expect("a number"));
    let mut rng = Rng(17);
    let mut below = |n: usize| (rng.next() % n as u64) as usize;
    let (mut read, mut refusals, mut other_trips, mut forwards, mut panics) =
        (0, 0, 0, 0, Vec::new());
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for street in [restricted_grid(3), cut_town(4)] {
        let (net, pts) = town(street, 7);
        let n_edges = net.street().n_edges();
        let starts = edges_with_restrictions(&net);
        let [whole, _, _, mapped] = in_every_format(&net);
        for bytes in [whole, mapped] {
            let right = trips(&Network::from_bytes(&bytes).unwrap(), &pts);
            let words = words_of_restrictions(&bytes);
            // the marks, by where they are after those of the first edges
            let flags: Vec<u8> = (net.street().edge_flags.iter())
                .flat_map(|f| f.to_le_bytes())
                .collect();
            let flags = bytes.windows(flags.len()).position(|w| w == flags).unwrap();
            for _ in 0..tries / 4 {
                let mut b = bytes.clone();
                let mut changes = Vec::new();
                for _ in 0..2 + below(2) {
                    let at = words[below(words.len())];
                    let other = words[below(words.len())];
                    let new = match below(8) {
                        0 => u32::MAX,
                        1 | 2 => below(4) as u32,
                        3 => u32::from_le_bytes(b[other..other + 4].try_into().unwrap()),
                        4 => u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) ^ 1,
                        _ => below(n_edges) as u32,
                    };
                    // there alone, or wherever that number is, as if of
                    // another street in both lists
                    let was = b[at..at + 4].to_vec();
                    let everywhere = below(2) == 0;
                    for &w in &words {
                        if w == at || (everywhere && b[w..w + 4] == was) {
                            b[w..w + 4].copy_from_slice(&new.to_le_bytes());
                        }
                    }
                    changes.push((at, new, everywhere));
                }
                if below(4) == 0 {
                    let at = flags + 4 * starts[below(starts.len())] as usize;
                    let new =
                        u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) ^ RESTRICTION_START;
                    b[at..at + 4].copy_from_slice(&new.to_le_bytes());
                    changes.push((at, new, false));
                }
                let b = resealed(b);
                let done = std::panic::catch_unwind(|| said(&b).map(|net| trips(&net, &pts)));
                match done {
                    Ok(Ok(got)) => {
                        read += 1;
                        other_trips += usize::from(got != right);
                        forwards += usize::from(got.0 != right.0);
                    }
                    Ok(Err(_)) => refusals += 1,
                    Err(_) => panics.push((bytes[8], changes)),
                }
            }
        }
    }
    std::panic::set_hook(hook);
    eprintln!(
        "{refusals} refused, {read} read, {other_trips} of them with other trips ({forwards} \
         of those searched forwards)"
    );
    assert!(panics.is_empty(), "{} panics: {panics:?}", panics.len());
    assert!(
        refusals > tries / 2 && read > tries / 100,
        "{refusals}, {read}"
    );
    // (some of the `only_` restrictions, of which less can be known)
    assert!(other_trips < tries / 50, "{other_trips}");
}
