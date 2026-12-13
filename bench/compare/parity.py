"""Compare two travel-time matrices in r5r's long format.

Usage: python parity.py [--car LIMIT [--restricted]] reference.csv candidate.csv

Files have from_id,to_id and one or more travel_time_pXX columns; every
percentile column present in both is compared. Pairs absent from a file are
unreachable there; an empty cell is NA. Reports reachability differences and
the share of pairs within 0 and 1 minute, per column. Exits 1 unless both
files have the same pairs and every compared column is equal on every pair
(NA included).

With --car LIMIT (a matrix by car, whose limit is LIMIT minutes), the
candidate is peabiru's and the reference r5r's, related as the difference
"car-turn-at-destination" makes them (see bench/compare/car_relation.R):
peabiru counts the turn onto the destination's street segment, so each time
is r5r's less one to plus two minutes, a pair may be in one file only when
its time is within a minute of LIMIT in the other, and at least half of the
times are r5r's. Exits 1 unless that holds. With --restricted too (a
network with turn restrictions), a time may also be r5r's less two minutes
(peabiru keeps the fastest way through a turn restriction, r5r the first),
and up to 0.1% of the times more than two minutes later (a restriction that
forbids the turn onto the destination's segment sends the car round).
"""
import csv
import sys
from collections import Counter


def load(path):
    with open(path, newline="") as f:
        r = csv.DictReader(f)
        cols = [c for c in r.fieldnames if c.startswith("travel_time_p")]
        data = {}
        for row in r:
            data[(row["from_id"], row["to_id"])] = {c: (int(row[c]) if row[c] not in ("", "NA") else None) for c in cols}
        return cols, data


def main(ref_path, cand_path, car_limit=None, restricted=False):
    rc, ref = load(ref_path)
    cc, cand = load(cand_path)
    cols = [c for c in rc if c in cc]
    both = ref.keys() & cand.keys()
    ok = bool(cols) and (ref.keys() == cand.keys() or car_limit is not None)
    if car_limit is not None:
        for c in cols:
            for k in ref.keys() ^ cand.keys():
                t = (ref.get(k) or cand.get(k))[c]
                if t is not None and t < car_limit - 1:
                    ok = False
    print(f"reference pairs {len(ref):,}  candidate pairs {len(cand):,}  both {len(both):,}")
    print(f"only in reference {len(ref.keys() - cand.keys()):,}  only in candidate {len(cand.keys() - ref.keys()):,}")
    for c in cols:
        diffs = Counter()
        na = 0
        for k in both:
            a, b = ref[k][c], cand[k][c]
            if a is None or b is None:
                na += a is not b
                continue
            diffs[b - a] += 1
        n = sum(diffs.values())
        if car_limit is None:
            ok &= na == 0 and diffs[0] == n
        else:
            low = -2 if restricted else -1
            detour = sum(v for d, v in diffs.items() if d > 2) if restricted else 0
            ok &= (all(d >= low and (d <= 2 or restricted) for d in diffs)
                   and detour <= 0.001 * n and (not n or diffs[0] >= n / 2))
        if not n:
            continue
        within1 = sum(v for d, v in diffs.items() if abs(d) <= 1)
        worst = sorted(diffs.items(), key=lambda kv: -abs(kv[0]))[:6]
        print(f"{c}: exact {diffs[0] / n:.4%}  within 1 min {within1 / n:.4%}  NA mismatches {na}  "
              f"largest: " + ", ".join(f"{d:+d}: {v:,}" for d, v in worst))
    if car_limit is not None:
        print("RESULT:", "CAR RELATION HOLDS" if ok else "DIFFERENT")
        return 0 if ok else 1
    print("RESULT:", "IDENTICAL" if ok else "DIFFERENT")
    return 0 if ok else 1


if __name__ == "__main__":
    args = sys.argv[1:]
    limit = None
    if args[:1] == ["--car"]:
        if len(args) < 2:
            sys.exit(__doc__)
        limit = int(args[1])
        args = args[2:]
    restricted = args[:1] == ["--restricted"]
    if restricted:
        if limit is None:
            sys.exit(__doc__)
        args = args[1:]
    if len(args) < 2:
        sys.exit(__doc__)
    sys.exit(main(args[0], args[1], limit, restricted))
