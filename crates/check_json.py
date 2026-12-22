#!/usr/bin/env python3
"""Second opinion on the JSON: check files against the rules in PLAN.md, sharing no code
with the generator. Usage: check_json.py FILE..."""
import json, math, sys

def wrap(a): return (a + math.pi) % (2 * math.pi) - math.pi
def head(a, b): return math.atan2(b[1] - a[1], b[0] - a[0])

def check(path):
    d = json.load(open(path)); bad = []
    N = {n["id"]: n for n in d["nodes"]}; E = d["edges"]
    out = {i: [] for i in N}; inn = {i: [] for i in N}
    for e in E: out[e["from"]].append(e); inn[e["to"]].append(e)
    want = dict(source=(0, 1), sink=(1, 0), diverge=(1, 2), merge=(2, 1))
    for i, n in N.items():
        if (len(inn[i]), len(out[i])) != want[n["kind"]]: bad.append(f"degree at {i}")
        if n["kind"] == "diverge" and sum(e["branch_at_from"] for e in out[i]) != 1: bad.append(f"branch at {i}")
        if n["kind"] == "merge" and sum(e["branch_at_to"] for e in inn[i]) != 1: bad.append(f"branch at {i}")
        # Is the branch really on the side it claims?
        if n["kind"] in ("diverge", "merge"):
            div = n["kind"] == "diverge"
            es = out[i] if div else inn[i]
            br = next(e for e in es if e["branch_at_from" if div else "branch_at_to"])["points"]
            co = next(e for e in es if not e["branch_at_from" if div else "branch_at_to"])["points"]
            k = 12 if div else -13
            h = head(co[k], co[k + 1]); q = min(br, key=lambda p: math.dist(p, co[k]))
            right = -math.sin(h) * (q[0] - co[k][0]) + math.cos(h) * (q[1] - co[k][1])
            if (right > 0) != (n["side"] == "R"): bad.append(f"side at {i}")
    for k in ("source", "sink"):
        if sorted(n["road"] for n in N.values() if n["kind"] == k) != list(range(d["roads"])): bad.append(k)
    trips = {}
    def walk(i, merged, src):
        n = N[i]
        if n["kind"] == "sink": trips[src, n["road"]] = trips.get((src, n["road"]), 0) + 1
        if n["kind"] == "diverge" and merged: bad.append(f"split after merge at {i}")
        for e in out[i]: walk(e["to"], merged or n["kind"] == "merge", src)
    for i, n in N.items():
        if n["kind"] == "source": walk(i, False, n["road"])
    if trips != {(a, b): 1 for a in range(d["roads"]) for b in range(d["roads"]) if a != b}: bad.append("trips")
    for e in E:
        P = e["points"]; g = [math.dist(a, b) for a, b in zip(P, P[1:])]
        if min(g) < 5 or max(g) > 20: bad.append(f"spacing on {e['id']}")
        for a, b, c in zip(P, P[1:], P[2:]):
            t = abs(wrap(head(b, c) - head(a, b)))
            if t and (math.dist(a, b) + math.dist(b, c)) / 2 / t < 150: bad.append(f"radius on {e['id']}"); break
        Z = e["heights"]
        if len(Z) != len(P) or min(Z) < 0: bad.append(f"heights of {e['id']}")
        elif any(abs(z - y) > 0.065 * d for y, z, d in zip(Z, Z[1:], g)): bad.append(f"slope on {e['id']}")
        for n, p in ((e["from"], P[0]), (e["to"], P[-1])):
            if math.dist(p, (N[n]["x"], N[n]["y"])) > 40: bad.append(f"end of {e['id']}")
    for i in N:
        for a in inn[i]:
            for b in out[i]:
                if abs(wrap(head(*a["points"][-2:]) - head(*b["points"][:2]))) > math.radians(10): bad.append(f"joint at {i}")
                if abs(a["heights"][-1] - b["heights"][0]) > 0.5: bad.append(f"step at {i}")
    for x, a in enumerate(E):
        for b in E[x + 1:]:
            sh = [(N[k]["x"], N[k]["y"]) for k in {a["from"], a["to"]} & {b["from"], b["to"]}]
            A, B = a["points"], b["points"]; cross, near = [], []
            for i, (p, p2) in enumerate(zip(A, A[1:])):
                j = 0
                while j + 1 < len(B):
                    q, q2 = B[j], B[j + 1]; gap = math.dist(p, q)
                    if gap > 60: j += int((gap - 40) / 20); continue
                    j += 1
                    r = (p2[0] - p[0], p2[1] - p[1]); s = (q2[0] - q[0], q2[1] - q[1]); w = (q[0] - p[0], q[1] - p[1])
                    den = r[0] * s[1] - r[1] * s[0]
                    if gap < 12 and not any(math.dist(p, n) < 400 for n in sh): near.append(p)
                    if abs(den) < 1e-9: continue
                    t = (w[0] * s[1] - w[1] * s[0]) / den; u = (w[0] * r[1] - w[1] * r[0]) / den
                    if 0 <= t <= 1 and 0 <= u <= 1 and not any(math.dist(p, n) < 15 for n in sh):
                        ang = abs(wrap(head(p, p2) - head(q, q2))); ang = math.degrees(min(ang, math.pi - ang))
                        cross.append(p)
                        up = abs(a["heights"][i] - b["heights"][j - 1])
                        if up < 20: bad.append(f"edges {a['id']},{b['id']} cross only {up:.0f} ft apart")
                        if ang < 20: bad.append(f"edges {a['id']},{b['id']} cross at {ang:.0f} degrees")
            if any(all(math.dist(p, c) > 45 for c in cross) for p in near): bad.append(f"edges {a['id']},{b['id']} too close")
    return path, bad

if __name__ == "__main__":
    res = [check(p) for p in sys.argv[1:]]
    for p, b in res:
        if b: print(p, b[:5])
    print(f"{sum(not b for _, b in res)}/{len(res)} files pass")
    sys.exit(any(b for _, b in res))
