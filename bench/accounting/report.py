"""Summarise a results directory: python3 -I report.py results/<run>"""
import json, re, sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
d = Path(sys.argv[1])
runs = [json.loads(l) for l in (d / "runs.jsonl").read_text().splitlines() if l.strip()]
errs = [r for r in runs if "harness_error" in r]
runs = [r for r in runs if "harness_error" not in r]
META = {}


def meta(task):
    if task not in META:
        META[task] = json.loads((HERE / "tasks" / task / "meta.json").read_text())
    return META[task]


def strict(r):
    """Final hidden results without the tests that hinge on a rule that could go either way."""
    flagged = set(meta(r["task"]).get("flag_tests", []))
    return [h["status"] for h in r["attempt_log"][-1]["hidden"] if h["why"] not in flagged]


def first_kind(r):
    a = r["attempt_log"][0]
    if any(s != "pass" for s in a["public"]):
        out = " ".join(a.get("public_output") or [h["output"] for h in a["hidden"]])
        if "crash" in a["public"]:
            bad = not a["compiles"] if "compiles" in a else all(s == "crash" for s in a["public"] + [h["status"] for h in a["hidden"]])
            return "does not compile" if bad else "stops with an error on an example"
        return "wrong result on an example"
    hs = [h["status"] for h in a["hidden"]]
    if "wrong" in hs:
        return "examples pass, hidden test silently wrong"
    if "crash" in hs:
        return "examples pass, hidden test stops with an error"
    return "all pass"


by = defaultdict(list)
for r in runs:
    by[(r["task"], r["lang"])].append(r)
    by[(f"ALL {meta(r['task'])['suite']}", r["lang"])].append(r)

print("| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | "
      "all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |")
print("|---|---|---|---|---|---|---|---|---|---|---|---|---|")
for (task, lang), rs in sorted(by.items(), key=lambda kv: (kv[0][0].startswith("ALL"), kv[0])):
    n = len(rs)
    print(f"| {task} | {lang} | {n} | {sum(r['first_try_pass'] for r in rs)}/{n} | {sum(r['attempts'] for r in rs)/n:.2f} | "
          f"{sum(r['final_hidden_pass'] == r['hidden_total'] for r in rs)}/{n} | {sum(r['silent_wrong'] for r in rs)}/{n} | "
          f"{sum(r['final_hidden_wrong'] for r in rs)} | {sum(r['final_hidden_crash'] for r in rs)} | "
          f"{sum(all(s == 'pass' for s in strict(r)) for r in rs)}/{n} | {sum(r['final_public_pass'] and 'wrong' in strict(r) for r in rs)}/{n} | "
          f"{sum(r['tokens_in'] for r in rs)//n} / {sum(r['tokens_out'] for r in rs)//n} | ${sum(r['cost_usd'] for r in rs)/n:.3f} |")
tot_in = sum(r["tokens_in"] for r in runs); tot_out = sum(r["tokens_out"] for r in runs)
print(f"\nTotal: {len(runs)} runs, {sum(r['attempts'] for r in runs)} model calls, {tot_in} input + {tot_out} output tokens, "
      f"${sum(r['cost_usd'] for r in runs):.2f} at API prices.")
print("Models seen:", {m for r in runs for a in r["attempt_log"] for m in a["models"]}, "| files written by the model:",
      {f for r in runs for a in r["attempt_log"] for f in a["files_written"]} or "none")
print("Runs that never passed the examples:", [(r["task"], r["lang"], r["rep"]) for r in runs if not r["final_public_pass"]] or "none")
if errs:
    print("Harness errors:", [(e["task"], e["lang"], e["rep"], e["harness_error"]) for e in errs])

for suite in sorted({meta(r["task"])["suite"] for r in runs}):
    print(f"\n## First attempt, {suite} suite")
    for lang in ("sarfar", "python"):
        c = Counter(first_kind(r) for r in runs if r["lang"] == lang and meta(r["task"])["suite"] == suite)
        print(f"- {lang}: " + "; ".join(f"{k}: {v}" for k, v in c.most_common()))

print("\n## SARFAR compiler diagnostics seen (number of attempts that hit each id)")
ids = Counter()
for r in runs:
    if r["lang"] == "sarfar":
        for a in r["attempt_log"]:
            out = " ".join(a.get("public_output") or []) + " ".join(h["output"] for h in a["hidden"][:1])
            for i in set(re.findall(r"E\d{4}", out)):
                ids[i] += 1
print(", ".join(f"{k} x{v}" for k, v in ids.most_common()) or "none")

print("\n## Hidden tests failed in the final attempt")
fails = defaultdict(Counter)
for r in runs:
    flagged = set(meta(r["task"]).get("flag_tests", []))
    for h in r["attempt_log"][-1]["hidden"]:
        if h["status"] != "pass":
            fails[(r["task"], r["lang"])][(h["why"] + (" ⚑" if h["why"] in flagged else ""), h["status"])] += 1
for k, v in sorted(fails.items()):
    n = len(by[k])
    for (why, st), c in sorted(v.items()):
        print(f"- {k[0]} {k[1]}: {why} [{st}] {c}/{n} runs")
