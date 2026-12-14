"""Compare two accessibility tables in r5r's format.

Usage: python accessibility.py [--car | --bicycle] reference.csv candidate.csv

Files have id, opportunity, percentile, [cutoff,] accessibility, one row per
key. Values are parsed as doubles (r5r's baseline is written with %.17g and
peabiru writes the shortest round-trip form, so equal doubles compare equal).
Prints, per opportunity column and overall: rows, exact matches, max absolute
and max relative difference (with the worst row), and whether the row order
is the same. Exits 1 unless every row is equal and in the same order.

With --car (accessibility by car, peabiru's against r5r's): peabiru counts
the turn onto the destination's street segment (the difference
"car-turn-at-destination"), so its car times are r5r's less one to plus two
minutes and the values differ; as bench/compare/py_parity.py does, the rows
(every column but accessibility, in order) must be r5r's, and the values
are reported, not compared.

With --bicycle (accessibility by bicycle below max_lts = 4, peabiru's
against r5r's): peabiru walks the parts of the end street segments a
cyclist may not ride (the difference "bicycle-end-parts"), so its times are
r5r's or later; the rows must be r5r's and every value r5r's or lower (to a
relative 1e-12).
"""
import csv
import sys


def load(path):
    with open(path, newline="") as f:
        r = csv.DictReader(f)
        keys = [c for c in r.fieldnames if c != "accessibility"]
        rows = []
        for row in r:
            rows.append((tuple(row[k] for k in keys), float(row["accessibility"])))
        return keys, rows


def main(ref_path, cand_path, car=False, bicycle=False):
    rk, ref = load(ref_path)
    ck, cand = load(cand_path)
    if rk != ck:
        print(f"FAIL columns differ: {rk} vs {ck}")
        sys.exit(1)
    rd, cd = dict(ref), dict(cand)
    same_order = [k for k, _ in ref] == [k for k, _ in cand]
    only_ref, only_cand = len(rd.keys() - cd.keys()), len(cd.keys() - rd.keys())
    opp = rk.index("opportunity")
    groups = {}
    for k in rd.keys() & cd.keys():
        groups.setdefault(k[opp], []).append(k)
    total = [0, 0, 0.0, 0.0, None]
    lines = []
    for name in sorted(groups):
        n = exact = 0
        max_abs = max_rel = 0.0
        worst = None
        for k in groups[name]:
            a, b = rd[k], cd[k]
            n += 1
            if a == b:
                exact += 1
                continue
            d = abs(a - b)
            rel = d / max(abs(a), abs(b))
            if d > max_abs:
                max_abs, worst = d, (k, a, b)
            max_rel = max(max_rel, rel)
        lines.append(f"  {name:<12} rows {n:>6}  exact {exact:>6}  max abs {max_abs:.3g}  max rel {max_rel:.3g}"
                     + (f"  worst {worst[0]} r5r {worst[1]!r} peabiru {worst[2]!r}" if worst else ""))
        total[0] += n
        total[1] += exact
        if max_abs > total[2]:
            total[2], total[4] = max_abs, worst
        total[3] = max(total[3], max_rel)
    if bicycle:
        rows_ok = total[0] == len(ref) == len(cand) and same_order
        above = [k for k in rd if k in cd and cd[k] > rd[k] + 1e-12 * max(1.0, abs(rd[k]))]
        lower = sum(1 for k in rd if k in cd and cd[k] < rd[k])
        status = "OK" if rows_ok and not above else "DIFF"
        print(f"{status} (bicycle: at most r5r's) rows r5r {len(ref)} peabiru {len(cand)} "
              f"compared {total[0]} exact {total[1]} lower {lower} above {len(above)} "
              f"sum r5r {sum(rd.values()):.6g} peabiru {sum(cd.values()):.6g} same order {same_order}")
        print("\n".join(lines))
        return 0 if status == "OK" else 1
    if car:
        status = "OK" if (total[0] == len(ref) == len(cand) and same_order) else "DIFF"
        print(f"{status} (car: rows compared, values reported) rows r5r {len(ref)} peabiru "
              f"{len(cand)} compared {total[0]} exact {total[1]} max abs {total[2]:.3g} "
              f"max rel {total[3]:.3g} same order {same_order}")
        print("\n".join(lines))
        return 0 if status == "OK" else 1
    status = "OK" if (total[1] == total[0] == len(ref) == len(cand) and same_order) else "DIFF"
    print(f"{status} rows r5r {len(ref)} peabiru {len(cand)} compared {total[0]} exact {total[1]} "
          f"max abs {total[2]:.3g} max rel {total[3]:.3g} same order {same_order} "
          f"only r5r {only_ref} only peabiru {only_cand}")
    if status != "OK":
        print("\n".join(lines))
    return 0 if status == "OK" else 1


if __name__ == "__main__":
    args = sys.argv[1:]
    car = args[:1] == ["--car"]
    bicycle = args[:1] == ["--bicycle"]
    if car or bicycle:
        args = args[1:]
    if len(args) < 2:
        sys.exit(__doc__)
    sys.exit(main(args[0], args[1], car, bicycle))
