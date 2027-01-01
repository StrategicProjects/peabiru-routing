#!/usr/bin/env python3
"""Write river_osm.pbf, the streets that the tests of tolls, ferries and
unpaved streets use, where the tests of each package look for it:

    python3 tools/river_sample.py

An invented place in the Atlantic: two towns with a river between them, and an
island. From one town to the other there are, from the fastest to the slowest,
a bridge with a toll, a causeway of gravel, a ferry, and a paved road far
around. The island has a ferry alone, from a harbour at the end of a road with
a toll and of a longer one without. The same bytes come out every time.
"""

import struct
from pathlib import Path

LAT, LON = -80_000_000, -340_000_000  # 1e-7 degrees
BLOCK = 20_000  # some 220 m

nodes = {}  # (x, y) in blocks -> id
ways = []


def way(points, **tags):
    refs = [nodes.setdefault(p, len(nodes) + 1) for p in points]
    ways.append((refs, {k.replace("__", ":"): v for k, v in tags.items()}))


def street(points, name, highway="residential", surface="asphalt", **tags):
    way(points, highway=highway, name=name, surface=surface, **tags)


def town(x0, columns, rows, name):
    """Streets to the east and avenues to the north, every one of them paved."""
    for y in range(rows):
        kind = "secondary" if y == 4 else "residential"
        # one street of each town has stones
        surface = "sett" if y == 2 else "asphalt"
        street([(x0 + x, y) for x in range(columns)], f"{name} Street {y + 1}", kind, surface)
    for x in range(columns):
        street([(x0 + x, y) for y in range(rows)], f"{name} Avenue {x + 1}")


town(0, 8, 8, "West")
town(17, 7, 7, "East")
street([(7, 4), (12, 4), (17, 4)], "River Bridge", "trunk", ref="T 1", toll="yes", maxspeed="80", bridge="yes")
street([(7, 1), (11, 0.5), (17, 1)], "Old Causeway", "unclassified", "gravel")
way([(7, 6), (12, 6.5), (17, 6)], route="ferry", name="River Ferry", duration="00:05", motor_vehicle="yes")
street([(0, 0), (0, -18), (23, -18), (23, 0)], "Long Way Round", "primary", maxspeed="60")
# nothing says what this one is made of: its class does
way([(0, 7), (-4, 9), (-4, 12)], highway="unclassified", name="Farm Lane")
street([(7, 7), (8, 11)], "Harbour Road", "secondary", toll="yes")
street([(3, 7), (3, 14), (8, 14), (8, 11)], "Coast Street", "tertiary")
way([(8, 11), (12, 13)], route="ferry", name="Island Ferry")
street([(12, 13), (13, 13), (14, 13)], "Island Street")
street([(13, 13), (13, 14), (14, 14), (14, 13)], "Chapel Lane", surface="earth")


def varint(n):
    out = b""
    while n > 0x7F:
        out += bytes([n & 0x7F | 0x80])
        n >>= 7
    return out + bytes([n])


def number(field, n):
    return varint(field << 3) + varint(n)


def data(field, content):
    content = content if isinstance(content, bytes) else content.encode()
    return varint(field << 3 | 2) + varint(len(content)) + content


def deltas(field, values):
    """Packed sint64, each the difference from the one before."""
    out, last = b"", 0
    for v in values:
        out += varint((v - last) << 1 if v >= last else ((last - v) << 1) - 1)
        last = v
    return data(field, out)


def blob(kind, block):
    content = data(1, block)  # raw: no compression whose bytes could change
    header = data(1, kind) + number(3, len(content))
    return struct.pack(">I", len(header)) + header + content


def pbf():
    texts = [""]

    def text(s):
        if s not in texts:
            texts.append(s)
        return texts.index(s)

    places = [(LAT + round(y * BLOCK), LON + round(x * BLOCK)) for x, y in nodes]
    dense = deltas(1, nodes.values())
    # coordinates are in units of 100 nanodegrees (the granularity)
    dense += deltas(8, [lat for lat, _ in places]) + deltas(9, [lon for _, lon in places])
    drawn = b""
    for i, (refs, tags) in enumerate(ways, 1):
        keys = b"".join(varint(text(k)) for k in tags)
        values = b"".join(varint(text(v)) for v in tags.values())
        drawn += data(3, number(1, i) + data(2, keys) + data(3, values) + deltas(8, refs))
    table = b"".join(data(1, t) for t in texts)
    block = data(1, table) + data(2, data(2, dense)) + data(2, drawn)
    header = data(4, "OsmSchema-V0.6") + data(4, "DenseNodes") + data(16, "peabiru river sample")
    return blob("OSMHeader", header) + blob("OSMData", block)


if __name__ == "__main__":
    root = Path(__file__).resolve().parents[1]
    for place in ("r/tests/testthat/fixtures", "python/tests/data", "js/tests/data"):
        path = root / place / "river_osm.pbf"
        path.write_bytes(pbf())
        print(path.relative_to(root), path.stat().st_size, "bytes")
