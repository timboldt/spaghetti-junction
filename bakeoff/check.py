"""Independent checks on one generated interchange (the JSON described in PLAN.md)."""
import math
from collections import defaultdict

MIN_RADIUS = 150.0
RADIUS_TOLERANCE = 0.9      # allow 10% for measuring curvature on a polyline
RADIUS_WINDOW = 40.0        # feet over which heading change is measured
MIN_CROSSING_DEG = 20.0
MIN_GAP = 12.0
NODE_REACH = 40.0
JOIN_DEG = 10.0
NEAR_NODE = 400.0           # paths sharing a node may be close within this distance of it
SAMPLE = 10.0


def check(doc, roads, seed):
    """Return a list of (kind, detail). Empty means valid."""
    try:
        bad = structure(doc, roads, seed)
        if bad:
            return bad  # later checks assume a sound structure
        return traffic(doc, roads) + geometry(doc)
    except (KeyError, TypeError, ValueError, IndexError, AttributeError) as e:
        return [("format", f"{type(e).__name__}: {e}")]


def tables(doc):
    ins, outs = defaultdict(list), defaultdict(list)
    for e in doc["edges"]:
        outs[e["from"]].append(e)
        ins[e["to"]].append(e)
    return {n["id"]: n for n in doc["nodes"]}, ins, outs


def structure(doc, roads, seed):
    bad = []
    if (doc["version"], doc["roads"], doc["seed"]) != (1, roads, seed):
        bad.append(("format", "version, roads or seed does not match the request"))
    nodes, ins, outs = tables(doc)
    if len(nodes) != len(doc["nodes"]) or len({e["id"] for e in doc["edges"]}) != len(doc["edges"]):
        bad.append(("format", "duplicate ids"))
    for e in doc["edges"]:
        if e["from"] not in nodes or e["to"] not in nodes:
            return bad + [("format", f"edge {e['id']} has an unknown node")]
        pts = e["points"]
        if len(pts) < 2 or not all(len(p) == 2 and all(math.isfinite(c) for c in p) for p in pts):
            return bad + [("format", f"edge {e['id']} has bad points")]
        gaps = [math.dist(a, b) for a, b in zip(pts, pts[1:])]
        if max(gaps) > 20.5:
            bad.append(("format", f"edge {e['id']} has points {max(gaps):.0f} ft apart"))
        if sum(gaps) < 1:
            return bad + [("format", f"edge {e['id']} has no length")]
    want = {"source": (0, 1), "sink": (1, 0), "diverge": (1, 2), "merge": (2, 1)}
    for i, n in nodes.items():
        kind = n["kind"]
        if kind not in want:
            bad.append(("format", f"node {i} has unknown kind {kind}"))
            continue
        got = (len(ins[i]), len(outs[i]))
        if got != want[kind]:
            bad.append(("degree", f"{kind} {i} is {got[0]}-in/{got[1]}-out"))
        if kind in ("diverge", "merge"):
            branches = [e["branch_at_from"] for e in outs[i]] if kind == "diverge" else \
                       [e["branch_at_to"] for e in ins[i]]
            if sum(map(bool, branches)) != 1 or n["side"] not in ("L", "R"):
                bad.append(("degree", f"{kind} {i} needs exactly one branch and a side"))
    for kind in ("source", "sink"):
        if sorted(n["road"] for n in nodes.values() if n["kind"] == kind) != list(range(roads)):
            bad.append(("degree", f"need exactly one {kind} per road"))
    return bad


def traffic(doc, roads):
    """Reachability, one path per trip, no cycles, no unused road, no weaving."""
    nodes, ins, outs = tables(doc)
    left = {i: len(ins[i]) for i in nodes}
    ready, order = [i for i in nodes if left[i] == 0], []
    while ready:
        i = ready.pop()
        order.append(i)
        for e in outs[i]:
            left[e["to"]] -= 1
            if left[e["to"]] == 0:
                ready.append(e["to"])
    if len(order) != len(nodes):
        return [("cycle", "the network contains a loop traffic could circle forever")]

    bad = []
    fwd = {i: defaultdict(int) for i in nodes}   # paths from each origin road
    back = {i: defaultdict(int) for i in nodes}  # paths to each destination road
    for i in order:
        if nodes[i]["kind"] == "source":
            fwd[i][nodes[i]["road"]] = 1
        for e in ins[i]:
            for r, c in fwd[e["from"]].items():
                fwd[i][r] += c
    for i in reversed(order):
        if nodes[i]["kind"] == "sink":
            back[i][nodes[i]["road"]] = 1
        for e in outs[i]:
            for r, c in back[e["to"]].items():
                back[i][r] += c
    for i, n in nodes.items():
        if n["kind"] != "source":
            continue
        for to in range(roads):
            c = back[i][to]
            if to != n["road"] and c == 0:
                bad.append(("unreachable", f"{n['road']}->{to}"))
            elif to != n["road"] and c > 1:
                bad.append(("ambiguous", f"{n['road']}->{to} has {c} paths"))
    trips = {e["id"]: {(a, b) for a in fwd[e["from"]] for b in back[e["to"]] if a != b}
             for e in doc["edges"]}
    bad += [("dead-road", f"edge {i} carries no trip") for i, t in trips.items() if not t]
    if not bad:
        bad += weaves(doc, trips)
    return bad


def weaves(doc, trips):
    """Follow each continuous carriageway, tracking groups of trips from left to right.

    A merge adds a group on its side. A diverge must take its trips from its own side
    without reaching past a group that stays."""
    nodes, ins, outs = tables(doc)
    bad = []
    for first in doc["edges"]:
        k = nodes[first["from"]]["kind"]
        if not (k == "source" or (k == "diverge" and first["branch_at_from"])):
            continue
        groups, e = [set(trips[first["id"]])], first
        while True:
            n = nodes[e["to"]]
            if n["kind"] == "sink" or (n["kind"] == "merge" and e["branch_at_to"]):
                break
            right = n["side"] == "R"
            if n["kind"] == "merge":
                joining = next(x for x in ins[n["id"]] if x["branch_at_to"])
                groups.insert(len(groups) if right else 0, set(trips[joining["id"]]))
                e = outs[n["id"]][0]
                continue
            leaving = set(trips[next(x for x in outs[n["id"]] if x["branch_at_from"])["id"]])
            while leaving:
                end = groups[-1 if right else 0] if groups else set()
                out = end & leaving
                leaving -= out
                end -= out
                if leaving and (end or not out):
                    bad.append(("weave", f"at node {n['id']}, {n['side']} exit is blocked"))
                    break
                if not end and groups:
                    groups.pop(-1 if right else 0)
            e = next(x for x in outs[n["id"]] if not x["branch_at_from"])
    return bad


def resample(pts, step=SAMPLE):
    """Evenly spaced points, keeping both ends."""
    at = [0.0]
    for a, b in zip(pts, pts[1:]):
        at.append(at[-1] + math.dist(a, b))
    count = max(1, round(at[-1] / step))
    out, j = [], 0
    for k in range(count + 1):
        d = at[-1] * k / count
        while j < len(pts) - 2 and at[j + 1] < d:
            j += 1
        span = at[j + 1] - at[j]
        t = (d - at[j]) / span if span else 0.0
        out.append(tuple(p + (q - p) * t for p, q in zip(pts[j], pts[j + 1])))
    return out, at[-1]


def heading(a, b):
    return math.atan2(b[1] - a[1], b[0] - a[0])


def turn(a, b):
    return (b - a + math.pi) % (2 * math.pi) - math.pi


def geometry(doc):
    nodes, ins, outs = tables(doc)
    bad = []
    paths = {e["id"]: resample(e["points"]) for e in doc["edges"]}
    edges = {e["id"]: e for e in doc["edges"]}

    for i, (pts, length) in paths.items():
        e = edges[i]
        for end, p in (("from", pts[0]), ("to", pts[-1])):
            n = nodes[e[end]]
            if math.dist(p, (n["x"], n["y"])) > NODE_REACH:
                bad.append(("disconnected", f"edge {i} is not at node {e[end]}"))
        step = length / (len(pts) - 1)
        w = max(1, round(RADIUS_WINDOW / step))
        heads = [heading(a, b) for a, b in zip(pts, pts[1:])]
        sharpest = max((abs(turn(heads[k], heads[k + 1])) for k in range(len(heads) - 1)), default=0)
        total = [0.0]
        for a, b in zip(heads, heads[1:]):
            total.append(total[-1] + turn(a, b))
        w = min(w, len(total) - 1)
        rate = max((abs(total[k + w] - total[k]) / (w * step) for k in range(len(total) - w)),
                   default=0) if w else 0
        if rate > 1 / (MIN_RADIUS * RADIUS_TOLERANCE):
            bad.append(("tight-curve", f"edge {i} has radius {1 / rate:.0f} ft"))
        elif math.degrees(sharpest) > 10:
            bad.append(("kink", f"edge {i} turns {math.degrees(sharpest):.0f} degrees at a point"))

    for i, n in nodes.items():
        for a in ins[i]:
            for b in outs[i]:
                pa, pb = paths[a["id"]][0], paths[b["id"]][0]
                d = abs(math.degrees(turn(heading(pa[-2], pa[-1]), heading(pb[0], pb[1]))))
                if d > JOIN_DEG:
                    bad.append(("kink", f"edges {a['id']} and {b['id']} meet at {d:.0f} degrees"))
        if n["kind"] in ("diverge", "merge"):
            side = drawn_side(n, ins[i], outs[i], paths)
            if side and side != n["side"]:
                bad.append(("wrong-side", f"node {i} says {n['side']} but is drawn {side}"))
    return bad + conflicts(edges, paths)


def drawn_side(n, ins, outs, paths):
    """Which side the branch really lies on, once the two paths are clearly apart."""
    if n["kind"] == "diverge":
        sel = sorted(outs, key=lambda e: bool(e["branch_at_from"]))
        main, branch = (paths[e["id"]][0] for e in sel)
    else:
        sel = sorted(ins, key=lambda e: bool(e["branch_at_to"]))
        main, branch = (paths[e["id"]][0][::-1] for e in sel)
    for k in range(1, min(len(main), len(branch))):
        if math.dist(main[k], branch[k]) >= MIN_GAP:
            ux, uy = main[k][0] - main[k - 1][0], main[k][1] - main[k - 1][1]
            if n["kind"] == "merge":
                ux, uy = -ux, -uy
            # y points down, so a positive cross product is to the driver's right
            c = ux * (branch[k][1] - main[k][1]) - uy * (branch[k][0] - main[k][0])
            return "R" if c > 0 else "L"
    return None


def conflicts(edges, paths):
    """Shallow crossings, and unconnected paths lying on top of each other."""
    cell = 25.0
    grid = defaultdict(list)
    for i, (pts, _) in paths.items():
        for k, (a, b) in enumerate(zip(pts, pts[1:])):
            grid[int((a[0] + b[0]) / 2 // cell), int((a[1] + b[1]) / 2 // cell)].append((i, k))

    def near_shared(i, k, j, m):
        for ei, pi, ki in ((edges[i], paths[i], k),):
            for ej, pj, kj in ((edges[j], paths[j], m),):
                for a in ("from", "to"):
                    for b in ("from", "to"):
                        if ei[a] == ej[b]:
                            si = pi[1] / (len(pi[0]) - 1)
                            sj = pj[1] / (len(pj[0]) - 1)
                            di = ki * si if a == "from" else pi[1] - ki * si
                            dj = kj * sj if b == "from" else pj[1] - kj * sj
                            if di < NEAR_NODE and dj < NEAR_NODE:
                                return True
        return False

    shallow, close = {}, {}
    for (cx, cy), here in grid.items():
        around = [s for dx in (-1, 0, 1) for dy in (-1, 0, 1) for s in grid.get((cx + dx, cy + dy), ())]
        for i, k in here:
            a, b = paths[i][0][k:k + 2]
            for j, m in around:
                if (i, k) >= (j, m):
                    continue
                if i == j and abs(k - m) * SAMPLE < 100:
                    continue
                c, d = paths[j][0][m:m + 2]
                angle = abs(math.degrees(turn(heading(a, b), heading(c, d))))
                angle = min(angle, 180 - angle)
                if angle >= MIN_CROSSING_DEG or (i != j and near_shared(i, k, j, m)):
                    continue
                key = tuple(sorted((str(i), str(j))))
                if intersects(a, b, c, d):
                    shallow[key] = min(angle, shallow.get(key, 90))
                else:
                    gap = math.dist(((a[0] + b[0]) / 2, (a[1] + b[1]) / 2),
                                    ((c[0] + d[0]) / 2, (c[1] + d[1]) / 2))
                    # perpendicular distance, so samples that are out of step don't matter
                    h = heading(a, b)
                    side = abs((c[0] - a[0]) * math.sin(h) - (c[1] - a[1]) * math.cos(h))
                    if gap < 2 * MIN_GAP and side < MIN_GAP - 0.5:
                        close[key] = min(side, close.get(key, 99))
    bad = [("shallow-crossing", f"edges {i} and {j} cross at {v:.0f} degrees")
           for (i, j), v in sorted(shallow.items())]
    bad += [("overlap", f"edges {i} and {j} run {v:.0f} ft apart")
            for (i, j), v in sorted(close.items()) if (i, j) not in shallow]
    return bad


def intersects(a, b, c, d):
    def cross(o, p, q):
        return (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0])
    return cross(a, b, c) * cross(a, b, d) < 0 and cross(c, d, a) * cross(c, d, b) < 0
