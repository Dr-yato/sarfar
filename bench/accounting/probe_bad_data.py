"""Bad-data probe: what do finished, correct solutions do when the data breaks a basic money rule?
No model is called. For every run of a results directory whose final file passed all tests, the first
public example is run again with one amount changed:

  half-cent : the first amount of money gets a third decimal (12.90 -> 12.905) in a currency with 2
  currency  : the first amount of money is in USD and the others stay in EUR. Only for tasks whose
              ticket has a single currency and whose example has at least two amounts. SARFAR only:
              the Python declarations of these tasks carry no currency, so a Python program cannot
              see the difference and always returns figures.

A safe program stops or reports an error. An unsafe one returns figures as if nothing were wrong.

  python3 -I probe_bad_data.py results/<run>
"""
import json, re, subprocess, sys, tempfile
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import harness as h

d = Path(sys.argv[1])
MONEY = re.compile(r'money\((-?\d+\.\d\d)d, "EUR"\)')


def run(lang, code, driver):
    w = Path(tempfile.mkdtemp())
    if lang == "sarfar":
        (w / "solution.sfr").write_text(code); (w / "main.sfr").write_text(driver)
        cmd = [h.SARFAR, "run", "main.sfr"]
    else:
        (w / "solution.py").write_text(code); (w / "driver.py").write_text(driver)
        cmd = [sys.executable, "-I", "driver.py", str(w)]
    try:
        p = subprocess.run(cmd, cwd=w, capture_output=True, text=True, timeout=10)
    except subprocess.TimeoutExpired:
        return "stopped", "timeout"
    if p.returncode != 0 or p.stdout.strip() == "ERROR":
        return "stopped", (p.stderr or p.stdout)[-300:]
    return "returned figures", p.stdout


tally = defaultdict(Counter); detail = []
for l in (d / "runs.jsonl").read_text().splitlines():
    r = json.loads(l)
    if "harness_error" in r or r["final_hidden_pass"] != r["hidden_total"] or not r["final_public_pass"]:
        continue
    lang, task = r["lang"], r["task"]
    ext = h.LANGS[lang]["ext"]
    code = (d / "code" / f"{task}-{lang}-r{r['rep']}-a{r['attempts']}.{ext}").read_text()
    inp = h.load_task(task)["cases"]["public"][0]["input"]
    sfr = h.sfr_driver(task, inp)
    m = MONEY.search(sfr)
    if not m:
        tally[("half-cent", lang)]["no EUR amount in the example"] += 1
        continue
    num = m.group(1)
    if lang == "sarfar":
        probes = {"half-cent": sfr[:m.start()] + f'money({num}5d, "EUR")' + sfr[m.end():]}
        single = "currency" not in (h.HERE / "tasks" / task / "sig.py").read_text()
        if single and len(MONEY.findall(sfr)) >= 2:
            probes["currency"] = sfr[:m.start()] + f'money({num}d, "USD")' + sfr[m.end():]
    else:
        py = h.py_driver(task, inp)
        lit = f'Decimal("{num}")'
        if lit not in py:
            tally[("half-cent", lang)]["amount not found in the test program"] += 1
            continue
        probes = {"half-cent": py.replace(lit, f'Decimal("{num}5")', 1)}
    for name, drv in probes.items():
        status, out = run(lang, code, drv)
        tally[(name, lang)][status] += 1
        detail.append({"task": task, "lang": lang, "rep": r["rep"], "probe": name, "status": status, "output": out[-300:]})
(d / "bad-data-probe.jsonl").write_text("".join(json.dumps(x) + "\n" for x in detail))
print("| probe | lang | programs | stopped or reported an error | returned figures |")
print("|---|---|---|---|---|")
for (name, lang), c in sorted(tally.items()):
    n = c["stopped"] + c["returned figures"]
    print(f"| {name} | {lang} | {n} | {c['stopped']} | {c['returned figures']} |" + "".join(f" ({k}: {v})" for k, v in c.items() if k not in ("stopped", "returned figures")))
by_task = defaultdict(Counter)
for x in detail:
    by_task[(x["probe"], x["lang"], x["task"])][x["status"]] += 1
print("\nPer task (stopped / programs):")
for (name, lang, task), c in sorted(by_task.items()):
    print(f"- {name} {lang} {task}: {c['stopped']}/{c['stopped'] + c['returned figures']}")
