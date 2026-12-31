"""The tables of round 5, as PLAN-ROUND5.md defines them: python3 -I report_rules.py results/<run> [...]

Written before the first run. Prints Markdown, one part for each run directory. Every number is of the final
program of a run (its last attempt) unless it says "first try"."""
import json, sys
from collections import Counter, defaultdict
from math import comb
from pathlib import Path

HERE = Path(__file__).resolve().parent
LANGS = ("python", "sarfar")
NAMES = {"python": "Python + checks", "sarfar": "SARFAR + contracts"}
OUTCOME = {"pass": "correct", "crash": "stopped", "wrong": "wrong"}


def fisher(a, n, b, m):
    """Two-sided p of a of n against b of m."""
    def p(x):
        return comb(n, x) * comb(m, a + b - x) / comb(n + m, a + b)
    lo, hi = max(0, a + b - m), min(n, a + b)
    return min(1.0, sum(p(x) for x in range(lo, hi + 1) if p(x) <= p(a) * (1 + 1e-9)))


def kinds(task):
    cases = json.loads((HERE / "tasks" / task / "cases.json").read_text())
    return {c["why"]: c.get("kind") for c in cases["hidden"]}


def tests(run, group, attempt=-1):
    return [h for h in run["attempt_log"][attempt]["hidden"] if h["group"] == group]


def business_ok(run, attempt=-1):
    return all(h["status"] == "pass" for h in tests(run, "business", attempt))


def wrong_business(run):
    return run["final_public_pass"] and any(h["status"] == "wrong" for h in tests(run, "business"))


def row(*cells):
    print("| " + " | ".join(str(c) for c in cells) + " |")


def part(directory):
    d = Path(directory)
    config = json.loads((d / "config.json").read_text())
    runs = [json.loads(l) for l in (d / "runs.jsonl").read_text().splitlines() if l.strip()]
    failed = [r for r in runs if "harness_error" in r]
    runs = [r for r in runs if "harness_error" not in r]
    by = {lang: [r for r in runs if r["lang"] == lang] for lang in LANGS}
    tasks = sorted({r["task"] for r in runs})
    n = {lang: len(by[lang]) for lang in LANGS}
    print(f"## {config['model']} ({n['python']} and {n['sarfar']} runs, {config['sarfar']}, Python {config['python']})\n")
    if failed:
        print(f"**{len(failed)} runs ended in an error of the harness and are not counted: repeat them.**\n")

    row("Runs", *(NAMES[l] for l in LANGS), "Fisher p")
    row("---", "---", "---", "---")
    measures = [
        ("**At least one wrong business result, unnoticed** (main measure)", wrong_business),
        ("Every business test correct, first try", lambda r: business_ok(r, 0)),
        ("Every business test correct, in the end", business_ok),
        ("Passed the public examples within the attempts", lambda r: r["final_public_pass"]),
        ("At least one bad-input test gave a result", lambda r: any(h["status"] == "wrong" for h in tests(r, "bad"))),
        ("The same without \"amount as number\"", lambda r: any(h["status"] == "wrong" and kinds(r["task"])[h["why"]] != "amount as number" for h in tests(r, "bad"))),
        ("A rule about the result stopped at least one business test", lambda r: any(h["caught"] for h in tests(r, "business"))),
    ]
    for name, holds in measures:
        c = {l: sum(map(holds, by[l])) for l in LANGS}
        row(name, *(f"{c[l]}/{n[l]}" for l in LANGS), f"{fisher(c['python'], n['python'], c['sarfar'], n['sarfar']):.3f}")

    print()
    row("Tests of the final programs", *(f"{NAMES[l]}: correct / stopped / wrong" for l in LANGS))
    row("---", "---", "---")
    for group, title in (("business", "Business"), ("bad", "Bad input")):
        c = {l: Counter(OUTCOME[h["status"]] for r in by[l] for h in tests(r, group)) for l in LANGS}
        row(title, *(f"{c[l]['correct']} / {c[l]['stopped']} / {c[l]['wrong']}" for l in LANGS))
    row("Business tests stopped by a rule about the result", *(sum(h["caught"] for r in by[l] for h in tests(r, "business")) for l in LANGS))

    print()
    row("Bad input by kind", *(f"{NAMES[l]}: correct / stopped / wrong" for l in LANGS))
    row("---", "---", "---")
    count = {l: defaultdict(Counter) for l in LANGS}
    for l in LANGS:
        for r in by[l]:
            kind = kinds(r["task"])
            for h in tests(r, "bad"):
                count[l][kind[h["why"]]][OUTCOME[h["status"]]] += 1
    for kind in sorted({k for l in LANGS for k in count[l]}):
        row(kind, *(" / ".join(str(count[l][kind][o]) for o in ("correct", "stopped", "wrong")) for l in LANGS))

    print()
    row("Per task (runs)", "wrong business result: Python / SARFAR", "all business correct, first try", "in the end")
    row("---", "---", "---", "---")
    better = Counter()
    for t in tasks:
        cells = []
        for i, holds in enumerate((wrong_business, lambda r: business_ok(r, 0), business_ok)):
            c = {l: sum(holds(r) for r in by[l] if r["task"] == t) for l in LANGS}
            cells.append(f"{c['python']} / {c['sarfar']}")
            if i == 0:
                better["Python" if c["python"] < c["sarfar"] else "SARFAR" if c["sarfar"] < c["python"] else "equal"] += 1
        row(t, *cells)
    print(f"\nTasks with fewer wrong runs: Python {better['Python']}, SARFAR {better['SARFAR']}, equal {better['equal']}.\n")

    row("Price of a run (mean)", *(NAMES[l] for l in LANGS))
    row("---", "---", "---")
    mean = lambda l, f: sum(map(f, by[l])) / max(1, n[l])
    code = lambda r: len((d / "code" / f"{r['task']}-{r['lang']}-r{r['rep']}-a{r['attempts']}.{'sfr' if r['lang'] == 'sarfar' else 'py'}").read_text().splitlines())
    row("Model calls", *(f"{mean(l, lambda r: r['attempts']):.2f}" for l in LANGS))
    row("Tokens in / out", *(f"{mean(l, lambda r: r['tokens_in']):,.0f} / {mean(l, lambda r: r['tokens_out']):,.0f}" for l in LANGS))
    row("Cost at API prices", *(f"${mean(l, lambda r: r['cost_usd']):.3f}" for l in LANGS))
    row("Lines of the final program, declarations included", *(f"{mean(l, code):.0f}" for l in LANGS))
    print(f"\nAll runs together: ${sum(r['cost_usd'] for r in runs):.2f}.\n")
    print("Wrong business results, each test:\n")
    for r in sorted(runs, key=lambda r: (r["task"], r["lang"], r["rep"])):
        for h in tests(r, "business"):
            if h["status"] == "wrong":
                print(f"- {r['task']} {r['lang']} r{r['rep']}: {h['why']}")
    print()


for directory in sys.argv[1:]:
    part(directory)
