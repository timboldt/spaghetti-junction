"""Run with: python3 bakeoff/test_check.py"""
import copy, math, unittest
from check import check, conflicts, drawn_side, geometry, resample, weaves


def line(a, b):
    n = max(1, math.ceil(math.dist(a, b) / 10))
    return [[a[0] + (b[0] - a[0]) * k / n, a[1] + (b[1] - a[1]) * k / n] for k in range(n + 1)]


def node(i, kind, x, y, **kw):
    return {"id": i, "kind": kind, "x": x, "y": y, **kw}


def edge(i, a, b, pts, bf=False, bt=False):
    return {"id": i, "from": a, "to": b, "branch_at_from": bf, "branch_at_to": bt, "points": pts}


def two_roads():
    return {"version": 1, "roads": 2, "seed": 5, "nodes": [
        node(0, "source", 0, 20, road=0), node(1, "sink", 1000, 20, road=1),
        node(2, "source", 1000, -20, road=1), node(3, "sink", 0, -20, road=0)],
        "edges": [edge(0, 0, 1, line((0, 20), (1000, 20))), edge(1, 2, 3, line((1000, -20), (0, -20)))]}


def arc(radius, degrees, turn=1):
    """Heading east from the origin. turn=1 bends right (y down)."""
    n = math.ceil(radius * math.radians(degrees) / 10)
    return [[radius * math.sin(t), turn * radius * (1 - math.cos(t))]
            for t in (math.radians(degrees) * k / n for k in range(n + 1))]


def kinds(bad):
    return {k for k, _ in bad}


class Checks(unittest.TestCase):
    def test_valid(self):
        self.assertEqual(check(two_roads(), 2, 5), [])

    def test_wrong_request_and_garbage(self):
        self.assertEqual(kinds(check(two_roads(), 2, 6)), {"format"})
        self.assertEqual(kinds(check({}, 2, 5)), {"format"})
        self.assertEqual(kinds(check([], 2, 5)), {"format"})

    def test_missing_edge(self):
        d = two_roads()
        d["edges"].pop()
        self.assertIn("degree", kinds(check(d, 2, 5)))

    def test_unreachable(self):
        d = two_roads()
        d["nodes"][1]["road"], d["nodes"][3]["road"] = 0, 1
        self.assertIn("unreachable", kinds(check(d, 2, 5)))

    def test_kink_and_gap(self):
        d = two_roads()
        d["edges"][0]["points"] = line((0, 20), (500, 200)) + line((500, 200), (1000, 20))[1:]
        self.assertTrue(kinds(check(d, 2, 5)) & {"kink", "tight-curve"})
        d["edges"][0]["points"] = line((0, 90), (1000, 90))
        self.assertIn("disconnected", kinds(check(d, 2, 5)))

    def curve(self, pts):
        return kinds(geometry({"nodes": [node(0, "source", *pts[0], road=0), node(1, "sink", *pts[-1], road=1)],
                               "edges": [edge(0, 0, 1, pts)]}))

    def test_radius(self):
        self.assertEqual(self.curve(arc(150, 270)), set())
        self.assertEqual(self.curve(arc(100, 90)), {"tight-curve"})

    def test_overlap(self):
        d = two_roads()
        for n in d["nodes"][2:]:
            n["y"] = 15
        d["edges"][1]["points"] = line((1000, 15), (0, 15))
        self.assertEqual(kinds(check(d, 2, 5)), {"overlap"})
        for n in d["nodes"][2:]:
            n["y"] = 8
        d["edges"][1]["points"] = line((1000, 8), (0, 8))
        self.assertEqual(check(d, 2, 5), [])

    def cross(self, degrees):
        t = math.radians(degrees)
        x, y = 500 * math.cos(t), 500 * math.sin(t)
        e = {0: edge(0, 0, 1, line((-500, 3), (500, 3))), 1: edge(1, 2, 3, line((-x, -y), (x, y)))}
        return kinds(conflicts(e, {i: resample(v["points"]) for i, v in e.items()}))

    def test_crossing_angle(self):
        self.assertEqual(self.cross(10), {"shallow-crossing"})
        self.assertEqual(self.cross(30), set())
        self.assertEqual(self.cross(90), set())

    def test_side(self):
        pts = lambda t: [[x + 100, y] for x, y in arc(400, 60, t)]
        for t, want in ((1, "R"), (-1, "L")):
            outs = [edge(1, 1, 2, line((100, 0), (600, 0))), edge(2, 1, 3, pts(t), bf=True)]
            p = {e["id"]: resample(e["points"]) for e in outs}
            self.assertEqual(drawn_side({"kind": "diverge"}, [], outs, p), want)
            # Driving the same drawing backwards turns the diverge into a merge on the other side.
            ins = [edge(1, 2, 1, outs[0]["points"][::-1]), edge(2, 3, 1, outs[1]["points"][::-1], bt=True)]
            p = {e["id"]: resample(e["points"]) for e in ins}
            self.assertEqual(drawn_side({"kind": "merge"}, ins, [], p), "L" if want == "R" else "R")

    def weave(self, merge_side, exit_side, leaving):
        """Traffic A joins traffic B, then some of it leaves."""
        a, b = {(0, 2), (0, 3)}, {(1, 2), (1, 3)}
        d = {"nodes": [node(0, "source", 0, 0), node(1, "source", 0, 0), node(2, "merge", 0, 0, side=merge_side),
                       node(3, "diverge", 0, 0, side=exit_side), node(4, "sink", 0, 0), node(5, "sink", 0, 0)],
             "edges": [edge(0, 0, 2, []), edge(1, 1, 2, [], bt=True), edge(2, 2, 3, []),
                       edge(3, 3, 4, []), edge(4, 3, 5, [], bf=True)]}
        return kinds(weaves(d, {0: a, 1: b, 2: a | b, 3: (a | b) - leaving, 4: leaving}))

    def test_weave(self):
        self.assertEqual(self.weave("R", "R", {(0, 3), (1, 3)}), {"weave"})
        self.assertEqual(self.weave("R", "L", {(1, 2), (1, 3)}), {"weave"})
        self.assertEqual(self.weave("R", "R", {(1, 2), (1, 3)}), set())
        self.assertEqual(self.weave("R", "R", {(1, 3)}), set())

    def test_does_not_change_input(self):
        d = two_roads()
        before = copy.deepcopy(d)
        check(d, 2, 5)
        self.assertEqual(d, before)


if __name__ == "__main__":
    unittest.main()
