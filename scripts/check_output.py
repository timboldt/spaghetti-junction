#!/usr/bin/env python3
"""Independent check of a cli JSON file against PLAN.md's "Fixed command line and output".

usage: check_output.py FILE.json [...]   (exit 1 if any file has problems)
"""
import json, math, sys
from collections import defaultdict


def seg_dist(q, a, b):
    ax, ay = a; bx, by = b; qx, qy = q
    dx, dy = bx - ax, by - ay
    l2 = dx * dx + dy * dy
    t = 0 if l2 == 0 else max(0, min(1, ((qx - ax) * dx + (qy - ay) * dy) / l2))
    return math.hypot(ax + t * dx - qx, ay + t * dy - qy)


def intersect(a, b, c, d):
    r = (b[0] - a[0], b[1] - a[1]); s = (d[0] - c[0], d[1] - c[1])
    den = r[0] * s[1] - r[1] * s[0]
    if abs(den) < 1e-12:
        return None
    t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / den
    u = ((c[0] - a[0]) * r[1] - (c[1] - a[1]) * r[0]) / den
    if 0 <= t < 1 and 0 <= u < 1:
        return (a[0] + t * r[0], a[1] + t * r[1]), r, s
    return None


def angle(v):
    return math.atan2(v[1], v[0])


def line_angle(u, v):
    d = abs((angle(u) - angle(v) + math.pi) % (2 * math.pi) - math.pi)
    return math.degrees(min(d, math.pi - d))


def check(doc):
    p = []
    n = doc["roads"]
    if doc.get("version") != 1:
        p.append("version != 1")
    nodes = {x["id"]: x for x in doc["nodes"]}
    edges = doc["edges"]
    outs, ins = defaultdict(list), defaultdict(list)
    for e in edges:
        outs[e["from"]].append(e); ins[e["to"]].append(e)
    srcs = {x["road"]: x["id"] for x in doc["nodes"] if x["kind"] == "source"}
    snks = {x["road"]: x["id"] for x in doc["nodes"] if x["kind"] == "sink"}
    if sorted(srcs) != list(range(n)) or sorted(snks) != list(range(n)):
        p.append("each road needs exactly one source and one sink")
    for x in doc["nodes"]:
        k, i, o = x["kind"], len(ins[x["id"]]), len(outs[x["id"]])
        want = {"source": (0, 1), "sink": (1, 0), "diverge": (1, 2), "merge": (2, 1)}[k]
        if (i, o) != want:
            p.append(f"node {x['id']} {k} has {i} in / {o} out")
        if k in ("diverge", "merge") and x.get("side") not in ("L", "R"):
            p.append(f"node {x['id']} missing side")
        if k == "diverge" and sum(e["branch_at_from"] for e in outs[x["id"]]) != 1:
            p.append(f"diverge {x['id']} needs exactly one branch")
        if k == "merge" and sum(e["branch_at_to"] for e in ins[x["id"]]) != 1:
            p.append(f"merge {x['id']} needs exactly one branch")
    # Exactly one path for every movement, all splits before merges.
    for a in range(n):
        for b in range(n):
            if a == b:
                continue
            paths = []
            def walk(v, kinds):
                if len(paths) > 1:
                    return
                if v == snks[b]:
                    paths.append(kinds); return
                for e in outs[v]:
                    walk(e["to"], kinds + [nodes[e["to"]]["kind"]])
            walk(srcs[a], [])
            if len(paths) != 1:
                p.append(f"movement {a}->{b} has {len(paths)} paths"); continue
            ks = [k for k in paths[0] if k in ("diverge", "merge")]
            if "merge" in ks and "diverge" in ks[ks.index("merge"):]:
                p.append(f"movement {a}->{b} diverges after merging (weave)")
    # Geometry.
    for e in edges:
        pts = e["points"]
        for q, r in zip(pts, pts[1:]):
            d = math.dist(q, r)
            if not 5 <= d <= 20:
                p.append(f"edge {e['id']} spacing {d:.3f}"); break
        f, t = nodes[e["from"]], nodes[e["to"]]
        if math.dist(pts[0], (f["x"], f["y"])) > 40 or math.dist(pts[-1], (t["x"], t["y"])) > 40:
            p.append(f"edge {e['id']} ends far from nodes")
        for a, b, c in zip(pts, pts[1:], pts[2:]):
            ab, bc, ca = math.dist(a, b), math.dist(b, c), math.dist(c, a)
            area2 = abs((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
            if area2 > 0 and ab * bc * ca / (2 * area2) < 150:
                p.append(f"edge {e['id']} radius {ab * bc * ca / (2 * area2):.1f}"); break
    # An edge must not cross or come back alongside itself.
    for e in edges:
        pts = e["points"]
        segs = list(zip(pts, pts[1:]))
        for i in range(len(segs)):
            for j in range(i + 3, len(segs)):
                a, b = segs[i]; c, d = segs[j]
                if max(a[0], b[0]) + 12 < min(c[0], d[0]) or max(c[0], d[0]) + 12 < min(a[0], b[0]):
                    continue
                if max(a[1], b[1]) + 12 < min(c[1], d[1]) or max(c[1], d[1]) + 12 < min(a[1], b[1]):
                    continue
                arc = sum(math.dist(*segs[k]) for k in range(i, j))
                if intersect(a, b, c, d) or (arc > 60 and seg_dist(a, c, d) < 12):
                    p.append(f"edge {e['id']} meets itself near ({a[0]:.0f},{a[1]:.0f})")
                    break
            else:
                continue
            break
    for x in doc["nodes"]:
        hs = [angle((e["points"][-1][0] - e["points"][-2][0], e["points"][-1][1] - e["points"][-2][1])) for e in ins[x["id"]]]
        hs += [angle((e["points"][1][0] - e["points"][0][0], e["points"][1][1] - e["points"][0][1])) for e in outs[x["id"]]]
        for i in range(len(hs)):
            for j in range(i + 1, len(hs)):
                d = math.degrees(abs((hs[i] - hs[j] + math.pi) % (2 * math.pi) - math.pi))
                if d > 10:
                    p.append(f"node {x['id']} heading mismatch {d:.1f}")
    cell = 40.0
    grid = defaultdict(list)
    for e in edges:
        for k, (a, b) in enumerate(zip(e["points"], e["points"][1:])):
            for gx in range(int(min(a[0], b[0]) // cell) - 1, int(max(a[0], b[0]) // cell) + 2):
                for gy in range(int(min(a[1], b[1]) // cell) - 1, int(max(a[1], b[1]) // cell) + 2):
                    grid[(gx, gy)].append((e["id"], k))
    byid = {e["id"]: e for e in edges}
    def shared(a, b):
        return {a["from"], a["to"]} & {b["from"], b["to"]}
    crossings = defaultdict(list)
    bad_pairs = set()
    for e in edges:
        for k, (a, b) in enumerate(zip(e["points"], e["points"][1:])):
            seen = set()
            for gx in range(int(min(a[0], b[0]) // cell), int(max(a[0], b[0]) // cell) + 1):
                for gy in range(int(min(a[1], b[1]) // cell), int(max(a[1], b[1]) // cell) + 1):
                    for (oid, ok) in grid[(gx, gy)]:
                        if oid <= e["id"] or (oid, ok) in seen:
                            continue
                        seen.add((oid, ok))
                        o = byid[oid]
                        hit = intersect(a, b, o["points"][ok], o["points"][ok + 1])
                        if hit:
                            at, r, s = hit
                            ang = line_angle(r, s)
                            crossings[(e["id"], oid)].append((at, ang))
                            near_shared = any(math.dist(at, (nodes[nn]["x"], nodes[nn]["y"])) <= 400 for nn in shared(e, o))
                            if ang < 20 and not near_shared:
                                p.append(f"edges {e['id']},{oid} cross at {ang:.1f} deg")
    for e in edges:
        for q in e["points"]:
            gx, gy = int(q[0] // cell), int(q[1] // cell)
            for (oid, ok) in grid[(gx, gy)]:
                if oid == e["id"] or (min(oid, e["id"]), max(oid, e["id"])) in bad_pairs:
                    continue
                o = byid[oid]
                d = seg_dist(q, o["points"][ok], o["points"][ok + 1])
                if d >= 12:
                    continue
                if any(math.dist(q, (nodes[nn]["x"], nodes[nn]["y"])) <= 400 for nn in shared(e, o)):
                    continue
                key = (min(oid, e["id"]), max(oid, e["id"]))
                if any(math.dist(q, at) <= 12 / max(math.sin(math.radians(ang)), 0.2) + 10 for at, ang in crossings[key]):
                    continue
                bad_pairs.add(key)
                p.append(f"edges {e['id']},{oid} within {d:.1f} ft at ({q[0]:.0f},{q[1]:.0f})")
    return p


if __name__ == "__main__":
    bad = 0
    for path in sys.argv[1:]:
        probs = check(json.load(open(path)))
        if probs:
            bad += 1
            print(f"{path}: {len(probs)} problem(s): " + "; ".join(probs[:6]))
    print(f"{len(sys.argv) - 1 - bad}/{len(sys.argv) - 1} files clean")
    sys.exit(1 if bad else 0)
