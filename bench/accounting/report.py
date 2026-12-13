"""Summarise a results directory: python3 -I report.py results/pilot-1"""
import json, sys
from collections import defaultdict
from pathlib import Path

d = Path(sys.argv[1])
runs = [json.loads(l) for l in (d / "runs.jsonl").read_text().splitlines() if l.strip()]
errs = [r for r in runs if "harness_error" in r]
runs = [r for r in runs if "harness_error" not in r]
by = defaultdict(list)
for r in runs:
    by[(r["task"], r["lang"])].append(r)
    suite = json.loads((Path(__file__).resolve().parent / "tasks" / r["task"] / "meta.json").read_text())["suite"]
    by[(f"ALL {suite}", r["lang"])].append(r)

print("| task | lang | runs | first-try pass | avg calls | final all-hidden pass | silent wrong runs | wrong hidden cases | crash hidden cases | tokens in/out per run | cost per run |")
print("|---|---|---|---|---|---|---|---|---|---|---|")
for (task, lang), rs in sorted(by.items(), key=lambda kv: (kv[0][0].startswith("ALL"), kv[0])):
    n = len(rs)
    print(f"| {task} | {lang} | {n} | {sum(r['first_try_pass'] for r in rs)}/{n} | {sum(r['attempts'] for r in rs)/n:.1f} | "
          f"{sum(r['final_hidden_pass'] == r['hidden_total'] for r in rs)}/{n} | {sum(r['silent_wrong'] for r in rs)}/{n} | "
          f"{sum(r['final_hidden_wrong'] for r in rs)} | {sum(r['final_hidden_crash'] for r in rs)} | "
          f"{sum(r['tokens_in'] for r in rs)//n} / {sum(r['tokens_out'] for r in rs)//n} | ${sum(r['cost_usd'] for r in rs)/n:.3f} |")
tot_in = sum(r["tokens_in"] for r in runs); tot_out = sum(r["tokens_out"] for r in runs)
calls = sum(r["attempts"] for r in runs)
print(f"\nTotal: {len(runs)} runs, {calls} model calls, {tot_in} input + {tot_out} output tokens, "
      f"${sum(r['cost_usd'] for r in runs):.2f} at API prices.")
models = {m for r in runs for a in r["attempt_log"] for m in a["models"]}
print("Models seen:", models, "| files written by the model:", {f for r in runs for a in r["attempt_log"] for f in a["files_written"]} or "none")
if errs:
    print("Harness errors:", [(e["task"], e["lang"], e["rep"], e["harness_error"]) for e in errs])
print("\nHidden cases failed in the final attempt:")
fails = defaultdict(lambda: defaultdict(int))
for r in runs:
    for h in r["attempt_log"][-1]["hidden"]:
        if h["status"] != "pass":
            fails[(r["task"], r["lang"])][(h["why"], h["status"])] += 1
for k, v in sorted(fails.items()):
    for (why, st), c in sorted(v.items()):
        print(f"- {k[0]} {k[1]}: {why} [{st}] x{c}")
