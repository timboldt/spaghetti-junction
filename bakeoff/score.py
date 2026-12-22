#!/usr/bin/env python3
"""Score a bake-off folder made by run.sh.

  score.py RESULTS                  build every entry, check the hidden seeds, make blind pictures
  score.py --usage-only MODEL_DIR   print cost, tokens and time for one entry
"""
import argparse, collections, csv, html, json, os, random, shutil, string, subprocess, time
from pathlib import Path

from check import check

LIMIT = 60  # seconds per picture, from PLAN.md


def usage(d):
    """Cost, tokens and time from the transcript. Missing values stay None."""
    init, result, touched, turns = {}, {}, 0, 0
    others = [p.name for p in d.parent.iterdir() if p.is_dir() and p.name != d.name]
    for line in (d / "transcript.jsonl").read_text().splitlines():
        try:
            ev = json.loads(line)
        except ValueError:
            continue
        if ev.get("type") == "system" and ev.get("subtype") == "init":
            init = init or ev
        elif ev.get("type") == "result":
            result = ev  # cost, tokens and API time are running totals...
            turns += ev.get("num_turns") or 0  # ...but turns restart when a background task wakes the model
        elif ev.get("type") == "assistant":
            for part in ev.get("message", {}).get("content", []):
                text = json.dumps(part.get("input", "")) if isinstance(part, dict) else ""
                touched += any(f"{o}/" in text for o in others) or "bakeoff/score" in text \
                    or "bakeoff/check" in text
    models = result.get("modelUsage") or {}
    total = lambda k: sum(m.get(k, 0) for m in models.values()) if models else None
    minutes = lambda ms: round(ms / 60000, 1) if ms is not None else None
    wall = d / "wall-seconds"
    dirty = d / "uncommitted.txt"
    return {
        "model": d.name,
        "outcome": result.get("subtype", "no result") + (" (error)" if result.get("is_error") else ""),
        "cost_usd": round(result["total_cost_usd"], 2) if "total_cost_usd" in result else None,
        "wall_min": round(int(wall.read_text()) / 60, 1) if wall.exists() else None,
        "api_min": minutes(result.get("duration_api_ms")),
        "turns": turns or None,
        "input": total("inputTokens"),
        "output": total("outputTokens"),
        "cache_read": total("cacheReadInputTokens"),
        "cache_write": total("cacheCreationInputTokens"),
        "models_used": " ".join(sorted(models)),
        "permission_mode": init.get("permissionMode"),
        "denied": len(result.get("permission_denials") or []),
        "peeked": touched,
        "uncommitted": len(dirty.read_text().splitlines()) if dirty.exists() else None,
    }


def generate(binary, repo, roads, seed, stem):
    """Run one picture. Returns (status, seconds, detail)."""
    svg, js = stem.with_suffix(".svg"), stem.with_suffix(".json")
    for f in (svg, js):
        f.unlink(missing_ok=True)
    t = time.monotonic()
    try:
        p = subprocess.run([binary, "--roads", str(roads), "--seed", str(seed), "--svg", svg, "--json", js],
                           cwd=repo, capture_output=True, text=True, timeout=LIMIT)
    except subprocess.TimeoutExpired:
        return "timeout", LIMIT, ""
    took = time.monotonic() - t
    if p.returncode == 2:
        return "unroutable", took, p.stderr[-300:]
    if p.returncode or not svg.exists() or not js.exists():
        return "crash", took, p.stderr[-300:]
    return "ok", took, ""


def build(d):
    """Build the committed code in a fresh checkout. Returns the program, or None."""
    src = d / "scored"
    if src.exists():
        shutil.rmtree(src)
    subprocess.run(["git", "clone", "-q", str(d / "repo"), str(src)], check=True)
    env = {**os.environ, "CARGO_HOME": str(d / "repo" / ".cargo-home")}
    p = subprocess.run(["cargo", "build", "--release", "-p", "cli", "--message-format=json"],
                       cwd=src, env=env, capture_output=True, text=True)
    (d / "build.log").write_text(p.stderr)
    found = [m["executable"] for m in map(json.loads, filter(lambda l: l.startswith("{"), p.stdout.splitlines()))
             if m.get("executable")]
    return (found[-1], src) if p.returncode == 0 and found else (None, src)


def score(d, roads, seeds):
    binary, repo = build(d)
    if not binary:
        return {"built": "no"}, []
    out = d / "generated"
    out.mkdir(exist_ok=True)
    rows, times = [], []
    for n in roads:
        for s in seeds:
            stem = out / f"n{n}-s{s}"
            status, took, detail = generate(binary, repo, n, s, stem)
            problems = []
            if status == "ok":
                try:
                    problems = check(json.loads(stem.with_suffix(".json").read_text()), n, s)
                except ValueError as e:
                    problems = [("format", f"unreadable JSON: {e}")]
                status = "invalid" if problems else "valid"
            times.append(took)
            rows.append({"roads": n, "seed": s, "status": status, "seconds": round(took, 2),
                         "problems": "; ".join(f"{k}: {v}" for k, v in problems) or detail})
    n, s = roads[0], seeds[0]
    first, again = out / f"n{n}-s{s}", out / "repeat"
    same = generate(binary, repo, n, s, again)[0] == "ok" and all(
        first.with_suffix(x).exists() and first.with_suffix(x).read_bytes() == again.with_suffix(x).read_bytes()
        for x in (".svg", ".json"))
    counts = collections.Counter(r["status"] for r in rows)
    kinds = collections.Counter(k for r in rows if r["status"] == "invalid"
                                for k in {p.split(":")[0] for p in r["problems"].split("; ")})
    return {"built": "yes", "valid": f"{counts['valid']}/{len(rows)}",
            "failures": " ".join(f"{k}={v}" for k, v in sorted(counts.items()) if k != "valid"),
            "problem_kinds": " ".join(f"{k}={v}" for k, v in kinds.most_common()),
            "median_sec": sorted(times)[len(times) // 2], "repeatable": "yes" if same else "no"}, rows


def blind(root, entries, roads, seeds):
    """Contact sheet with the models shuffled behind letters. The key is a separate file."""
    out = root / "blind"
    if out.exists():
        shutil.rmtree(out)
    out.mkdir()
    order = entries[:]
    random.SystemRandom().shuffle(order)
    key, body = {}, []
    for letter, d in zip(string.ascii_uppercase, order):
        key[letter] = d.name
        body.append(f"<h2>{letter}</h2><div>")
        for n in roads:
            for s in seeds:
                name, svg = f"{letter}-n{n}-s{s}.png", d / "generated" / f"n{n}-s{s}.svg"
                ok = svg.exists() and subprocess.run(
                    ["rsvg-convert", "-w", "900", svg, "-o", out / name], capture_output=True).returncode == 0
                cap = html.escape(f"{letter}: {n} roads, seed {s}")
                body.append(f"<figure><a href='{name}'><img src='{name}' alt='{cap}'></a><figcaption>{cap}</figcaption></figure>"
                            if ok else f"<figure class=none>No picture<figcaption>{cap}</figcaption></figure>")
        body.append("</div>")
    (out / "index.html").write_text(
        "<!doctype html><meta charset=utf-8><title>Blind comparison</title><style>body{font:16px system-ui;margin:2rem}"
        "div{display:flex;flex-wrap:wrap;gap:1rem}figure{margin:0;width:420px}img{width:100%;border:1px solid #bbb}"
        ".none{color:#a00}</style><h1>Rank these before opening blind-key.json</h1>" + "".join(body))
    (root / "blind-key.json").write_text(json.dumps(key, indent=2) + "\n")
    return out / "index.html"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("folder", type=Path)
    ap.add_argument("--usage-only", action="store_true")
    ap.add_argument("--roads", type=int, nargs="+", default=[3, 4])
    ap.add_argument("--first-seed", type=int, default=7301)
    ap.add_argument("--seeds", type=int, default=50, help="seeds per road count")
    ap.add_argument("--pictures", type=int, default=3, help="blind pictures per road count")
    a = ap.parse_args()
    root = a.folder.resolve()
    if a.usage_only:
        for k, v in usage(root).items():
            print(f"   {k:16} {v}")
        return
    entries = sorted(p.parent for p in root.glob("*/transcript.jsonl"))
    if not entries:
        ap.error(f"no entries in {root}")
    seeds = list(range(a.first_seed, a.first_seed + a.seeds))
    table = []
    for i, d in enumerate(entries, 1):
        print(f"Scoring entry {i} of {len(entries)}...", flush=True)
        summary, rows = score(d, a.roads, seeds)
        table.append({**usage(d), **summary})
        with open(d / "seeds.csv", "w", newline="") as f:
            w = csv.DictWriter(f, ["roads", "seed", "status", "seconds", "problems"])
            w.writeheader()
            w.writerows(rows)
    cols = list(dict.fromkeys(k for r in table for k in r))
    with open(root / "results.csv", "w", newline="") as f:
        w = csv.DictWriter(f, cols)
        w.writeheader()
        w.writerows(table)
    page = blind(root, entries, a.roads, seeds[:a.pictures])
    print(f"Rank the pictures first: {page}\nThen open: {root / 'blind-key.json'}\n      and: {root / 'results.csv'}")


if __name__ == "__main__":
    main()
