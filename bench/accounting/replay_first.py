"""python3 -I replay_first.py results/<dir>: no model calls. Re-runs every saved FIRST SARFAR attempt of a
finished run against all cases with the SARFAR binary in SARFAR_BIN, to see what a compiler change alone
does to the first-try count. The programs were written for the compiler of the original run."""
import json, sys, tempfile, concurrent.futures as cf
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import harness as h
out = Path(sys.argv[1])
runs = [json.loads(l) for l in (out / "runs.jsonl").read_text().splitlines() if l.strip()]
runs = [r for r in runs if r["lang"] == "sarfar" and "harness_error" not in r]
def one(r):
    t = h.load_task(r["task"]); w = tempfile.mkdtemp()
    code = (out / "code" / f"{r['task']}-sarfar-r{r['rep']}-a1.sfr").read_text()
    res = h.evaluate("sarfar", r["task"], code, t["cases"]["public"] + t["cases"]["hidden"], w)
    return r, all(x["status"] == "pass" for x in res), sorted({x["status"] for x in res})
with cf.ThreadPoolExecutor(4) as ex:
    rows = list(ex.map(one, runs))
was = sum(r["first_try_pass"] for r, _, _ in rows); now = sum(ok for _, ok, _ in rows)
print(f"{out.name}: first attempts passing every test: {was}/{len(rows)} in the original run, {now}/{len(rows)} with {h.SARFAR}")
for r, ok, st in rows:
    if ok != r["first_try_pass"]:
        print(f"  {r['task']} r{r['rep']}: {'now passes' if ok else 'NOW FAILS ' + str(st)}")
still = [(r, st) for r, ok, st in rows if not ok]
print("still failing:", ", ".join(f"{r['task']} r{r['rep']}" for r, _ in still))
