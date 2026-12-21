"""Re-check every SARFAR attempt of a run that did not compile and list the diagnostics.
  python3 -I analyze_sarfar.py results/<run> [--full]"""
import json, re, subprocess, sys, tempfile
from collections import Counter, defaultdict
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import harness as h

d = Path(sys.argv[1]); full = "--full" in sys.argv
runs = [json.loads(l) for l in (d / "runs.jsonl").read_text().splitlines() if l.strip()]
per_id = Counter(); per_kind = Counter(); runs_kind = defaultdict(set); examples = defaultdict(list); first_fail = Counter()
for r in runs:
    if r.get("lang") != "sarfar" or "harness_error" in r:
        continue
    t = h.load_task(r["task"])
    for a in r["attempt_log"]:
        if a.get("compiles", True):
            continue
        code = (d / "code" / f"{r['task']}-sarfar-r{r['rep']}-a{a['n']}.sfr").read_text()
        w = Path(tempfile.mkdtemp())
        (w / "solution.sfr").write_text(code)
        if h.is_json(r["task"]):      # a JSON task has no test program: the solution file is checked as it is
            out = subprocess.run([h.SARFAR, "check", "solution.sfr"], cwd=w, capture_output=True, text=True).stderr
        else:
            (w / "main.sfr").write_text(h.sfr_driver(r["task"], t["cases"]["public"][0]["input"]))
            out = subprocess.run([h.SARFAR, "check", "main.sfr"], cwd=w, capture_output=True, text=True).stderr
        lines = code.splitlines()
        seen = set()
        for m in re.finditer(r"error\[SFR-(E\d{4})\]: ([^\n]*)\n\s*--> [^\n]*?(\w+\.sfr):(\d+):(\d+)", out):
            eid, msg, fname, ln = m.group(1), m.group(2), m.group(3), int(m.group(4))
            src = lines[ln - 1].strip() if fname == "solution.sfr" and ln <= len(lines) else "(test program)"
            kind = eid + " " + re.sub(r"`[^`]*`", "`_`", msg)
            m2 = re.search(r"type `(\w+)`", msg)
            if eid == "E0029" and m2:
                kind = f"E0029 cannot move a `{m2.group(1)}` out of a borrowed value"
            per_id[eid] += 1; per_kind[kind] += 1; runs_kind[kind].add((r["task"], r["rep"]))
            if kind not in seen:
                seen.add(kind); examples[kind].append((r["task"], r["rep"], a["n"], msg, src))
        if a["n"] == 1:
            first_fail[tuple(sorted({k.split()[0] for k in seen}))] += 1
print("Diagnostics by kind (count of diagnostics; runs affected):")
for k, v in per_kind.most_common():
    print(f"- {k}: {v} diagnostics in {len(runs_kind[k])} runs")
    for e in examples[k][: (50 if full else 3)]:
        print(f"    {e[0]} r{e[1]} a{e[2]}: {e[3]} | {e[4][:120]}")
print("\nFirst attempts that did not compile, by the set of ids:")
for k, v in first_fail.most_common():
    print(f"- {', '.join(k)}: {v}")
