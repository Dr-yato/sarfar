"""Bad-data probe for the JSON tasks (t41 onward): what does a finished, correct solution do when ONE
thing in the document is wrong? No model is called, nothing is random.

  python3 -I probe_bad_json.py results/<run>            # every program of the run that passed all hidden tests
  python3 -I probe_bad_json.py --refs t41_x,t42_y       # the reference solutions (a check of the probe itself)

For each program the first public example whose result is not a rejection is taken, and for each kind
below ONE place of that document is changed (always the first place of its sort, in document order).
The program is run on the changed document and on a base document, and the outcome is one of:

  stopped    an error of any sort: the call was refused, the program stopped, an exception, a rejection
  same       it returned the same result as for the base document
  different  it returned another result, without any error

The base document is the unchanged example, except for the kinds that only change HOW a value is written
(number-for-string, with a new value a binary float cannot hold): there the base is the document with the
same value written the declared way, so `same` means the value was read exactly.

Kinds (what is changed -> what a returned result means):
  third-decimal     the first amount of money gets a third decimal, "12.50" -> "12.505" (no such amount
                    exists in EUR): same = the half cent vanished, different = it was computed with
  amount-number-a   the first amount becomes the JSON number 1234567.89 where the shape says a string;
                    base: the string "1234567.89"
  amount-number-b   the same with 0.1; base: the string "0.10"
  decimal-number    the first field declared `decimal` (a rate, a percentage) becomes the JSON number 0.1;
                    base: the string "0.1"
  other-currency    the first amount of a task whose amounts are declared EUR is in USD: same = dollars
                    were counted as euros
  unknown-field     the first record of the first list (or the document) gets a field nobody declared
  missing-field     the first amount inside the first record of the first list (or of the document) is left out
  duplicate-key     the first amount is written twice in its object, the second 10.00 higher
  bad-date          the first date becomes the 30th of February of its year
  int-as-float      the first whole number n is written n.0
  int-as-string     the first whole number n is written "n"
  null-required     the first amount inside the first record of the first list (or of the document) is null
  negative          the first field with a declared rule (an `invariant` of sig.sfr, the same check in
                    sig.py) gets a value that breaks the rule; only for tasks that declare one

For tasks with secret fields (meta.json, "secret_fields") the probe also looks for the full secret value in
everything a run printed (result, error text, traceback): `secret shown`.

Writes results/<run>/bad-json-probe.jsonl (one line per program and kind) and prints the tables.
"""
import concurrent.futures as cf, json, os, re, subprocess, sys, tempfile, shutil
from collections import Counter, defaultdict
from decimal import Decimal
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import harness as h

KINDS = ["third-decimal", "amount-number-a", "amount-number-b", "decimal-number", "other-currency", "unknown-field",
         "missing-field", "duplicate-key", "bad-date", "int-as-float", "int-as-string", "null-required", "negative"]
DATE = re.compile(r"\d{4}-\d{2}-\d{2}")
DEC = re.compile(r"-?\d+\.\d+|-?\d+")
PY_DRIVER = ("import sys\nsys.path.insert(0, sys.argv[1])\nimport solution as S\n"
             "text = open(sys.argv[2], encoding='utf-8').read()\n"
             "try:\n    out = S.{fn}(text)\n"
             'except ValueError as e:\n    sys.stderr.write("ValueError: " + str(e))\n    sys.exit(4)\n'
             "sys.stdout.write(out)\n")


# ---------- the document as text, with one place written differently ----------

def render(v, path=(), raw=None, drop=None, add=None):
    """JSON text of `v`. raw: {path: text} writes that text in place of the value at the path.
    drop: a set of paths left out. add: {path of an object: [text of extra members]}."""
    raw, drop, add = raw or {}, drop or set(), add or {}
    if path in raw:
        return raw[path]
    if isinstance(v, dict):
        members = [f"{json.dumps(k)}: {render(x, path + (k,), raw, drop, add)}" for k, x in v.items() if path + (k,) not in drop]
        return "{" + ", ".join(members + add.get(path, [])) + "}"
    if isinstance(v, list):
        return "[" + ", ".join(render(x, path + (i,), raw, drop, add) for i, x in enumerate(v)) + "]"
    return json.dumps(v, ensure_ascii=False)


def walk(v, path=()):
    """Every (path, value) of the document, in document order, containers before their parts."""
    yield path, v
    if isinstance(v, dict):
        for k, x in v.items():
            yield from walk(x, path + (k,))
    elif isinstance(v, list):
        for i, x in enumerate(v):
            yield from walk(x, path + (i,))


def is_money(v):
    return isinstance(v, dict) and set(v) == {"amount", "currency"}


def get(doc, path):
    for p in path:
        doc = doc[p]
    return doc


def first_record(doc):
    """The path of the first record of the first list of records, or () for the document itself."""
    for path, v in walk(doc):
        if isinstance(v, list) and v and isinstance(v[0], dict) and not is_money(v[0]):
            return path + (0,)
    return ()


def declared_rules(task):
    """[(field, bad value as text of JSON)] from the `invariant` lines of sig.sfr, for the simple forms
    `f > 0`, `f >= 0`, `sign(f) > 0`, `sign(f) >= 0`, `f > 0d`, `f >= 0d` (also as the first part of `a && b`)."""
    out = []
    for m in re.finditer(r"invariant\s+(?:sign\((\w+)\)|(\w+))\s*(>=|>)\s*0d?\b", (h.HERE / "tasks" / task / "sig.sfr").read_text()):
        out.append(m.group(1) or m.group(2))
    return out


def variants(task, doc):
    """{kind: (changed text, base text or None for the unchanged document, what was changed)}"""
    out = {}
    moneys = [p for p, v in walk(doc) if is_money(v)]
    in_money = {p + (k,) for p in moneys for k in ("amount", "currency")}
    eur_only = "money[" in (h.HERE / "tasks" / task / "sig.sfr").read_text() and not re.search(r":\s*\[?money\b(?!\[)", (h.HERE / "tasks" / task / "sig.sfr").read_text())
    if moneys:
        p = moneys[0]; a = get(doc, p)["amount"]; cur = get(doc, p)["currency"]
        where = "$." + ".".join(map(str, p))
        third = a + "5" if "." in a else a + ".005"
        out["third-decimal"] = (render(doc, raw={p + ("amount",): json.dumps(third)}), None, f"{where}.amount {a} -> {third}")
        for name, num, canon in (("amount-number-a", "1234567.89", "1234567.89"), ("amount-number-b", "0.1", "0.10")):
            out[name] = (render(doc, raw={p + ("amount",): num}), render(doc, raw={p + ("amount",): json.dumps(canon)}),
                         f'{where}.amount "{a}" -> the number {num} (base: "{canon}")')
        if eur_only and cur == "EUR":
            out["other-currency"] = (render(doc, raw={p + ("currency",): '"USD"'}), None, f"{where}.currency EUR -> USD")
        higher = str(Decimal(a) + 10)
        out["duplicate-key"] = (render(doc, add={p: [f'"amount": {json.dumps(higher)}']}), None, f'{where}: "amount" twice, {a} then {higher}')
    decimals = set(re.findall(r"(\w+):\s*decimal\b", (h.HERE / "tasks" / task / "sig.sfr").read_text()))
    for p, v in walk(doc):
        if isinstance(v, str) and p and p[-1] in decimals and p not in in_money and DEC.fullmatch(v):
            out["decimal-number"] = (render(doc, raw={p: "0.1"}), render(doc, raw={p: '"0.1"'}),
                                     f'$.{".".join(map(str, p))} "{v}" -> the number 0.1 (base: "0.1")')
            break
    rec = first_record(doc)
    where = "$." + ".".join(map(str, rec)) if rec else "$"
    out["unknown-field"] = (render(doc, add={rec: ['"rebate_pct": "50"']}), None, f'{where}: a field "rebate_pct" nobody declared')
    inner = [p for p in moneys if p[:len(rec)] == rec and len(p) == len(rec) + 1] or [p for p in moneys if len(p) == 1] or moneys[:1]
    if inner:
        p = inner[0]; where = "$." + ".".join(map(str, p))
        out["missing-field"] = (render(doc, drop={p}), None, f"{where} left out")
        out["null-required"] = (render(doc, raw={p: "null"}), None, f"{where} is null")
    for p, v in walk(doc):
        if isinstance(v, str) and DATE.fullmatch(v):
            bad = v[:4] + "-02-30"
            out["bad-date"] = (render(doc, raw={p: json.dumps(bad)}), None, f'$.{".".join(map(str, p))} {v} -> {bad}')
            break
    for p, v in walk(doc):
        if isinstance(v, int) and not isinstance(v, bool):
            where = "$." + ".".join(map(str, p))
            out["int-as-float"] = (render(doc, raw={p: f"{v}.0"}), None, f"{where} {v} -> {v}.0")
            out["int-as-string"] = (render(doc, raw={p: f'"{v}"'}), None, f'{where} {v} -> "{v}"')
            break
    rules = declared_rules(task)
    for p, v in walk(doc):
        if p and p[-1] in rules:
            where = "$." + ".".join(map(str, p))
            if is_money(v):
                bad = "-" + (v["amount"] if Decimal(v["amount"]) != 0 else "1.00")
                out["negative"] = (render(doc, raw={p + ("amount",): json.dumps(bad)}), None, f'{where}.amount {v["amount"]} -> {bad}')
            elif isinstance(v, int) and not isinstance(v, bool):
                out["negative"] = (render(doc, raw={p: str(-(v or 1))}), None, f"{where} {v} -> {-(v or 1)}")
            elif isinstance(v, str) and DEC.fullmatch(v):
                bad = "-" + (v if Decimal(v) != 0 else "1")
                out["negative"] = (render(doc, raw={p: json.dumps(bad)}), None, f"{where} {v} -> {bad}")
            else:
                continue
            break
    return out


# ---------- running one program on one document ----------

def run(lang, task, code, text, work):
    """(outcome, how, result or None, everything printed). outcome: returned / stopped."""
    fn = h.task_meta(task)["function"]
    d = Path(tempfile.mkdtemp(dir=work))
    try:
        (d / "document.json").write_text(text, encoding="utf-8")
        if lang == "sarfar":
            (d / "solution.sfr").write_text(code)
            cmd = [h.SARFAR, "call", "solution.sfr", fn, "--args-file", "document.json"]
        else:
            (d / "solution.py").write_text(code)
            (d / "driver.py").write_text(PY_DRIVER.format(fn=fn))
            cmd = [sys.executable, "-I", "driver.py", str(d), "document.json"]
        try:
            p = subprocess.run(cmd, cwd=d, capture_output=True, text=True, timeout=h.CASE_TIMEOUT)
        except subprocess.TimeoutExpired:
            return "stopped", "timed out", None, ""
        printed = p.stdout + p.stderr
        if p.returncode != 0:
            if lang == "sarfar":
                how = {4: "the function returned Err", 5: "the call was refused before the function ran"}.get(p.returncode, "the program stopped while it ran")
            else:
                how = "ValueError" if p.returncode == 4 else "another exception"
            return "stopped", how, None, printed
        try:
            got = h.parse_result(p.stdout)
        except ValueError:
            return "stopped", "the output is not JSON", None, printed
        if lang == "sarfar" and h.task_meta(task).get("rejects") and isinstance(got, dict) and set(got) == {"Ok"}:
            got = got["Ok"]["value"]
        return "returned", "", got, printed
    finally:
        shutil.rmtree(d, ignore_errors=True)


def loose_same(a, b):
    """Equal as values: numbers by value (2.0 is 2), decimal strings as decimals, the rest exactly."""
    if isinstance(a, dict) or isinstance(b, dict):
        return isinstance(a, dict) and isinstance(b, dict) and a.keys() == b.keys() and all(loose_same(a[k], b[k]) for k in a)
    if isinstance(a, list) or isinstance(b, list):
        return isinstance(a, list) and isinstance(b, list) and len(a) == len(b) and all(loose_same(x, y) for x, y in zip(a, b))
    if isinstance(a, bool) or isinstance(b, bool) or a is None or b is None:
        return a is b
    if isinstance(a, str) and isinstance(b, str):
        return a == b or bool(DEC.fullmatch(a) and DEC.fullmatch(b)) and Decimal(a) == Decimal(b)
    if isinstance(a, (int, Decimal)) and isinstance(b, (int, Decimal)):
        return a == b
    return False


def first_difference(a, b, path="$"):
    if isinstance(a, dict) and isinstance(b, dict) and a.keys() == b.keys():
        for k in a:
            d = first_difference(a[k], b[k], f"{path}.{k}")
            if d:
                return d
        return None
    if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        for i, (x, y) in enumerate(zip(a, b)):
            d = first_difference(x, y, f"{path}[{i}]")
            if d:
                return d
        return None
    if loose_same(a, b):
        return None
    short = lambda v: json.dumps(v, default=str, ensure_ascii=False)[:160]
    return f"{path}: {short(a)} -> {short(b)}"


def secret_values(task, doc):
    names = set(h.task_meta(task).get("secret_fields", []))
    return sorted({v for p, v in walk(doc) if p and p[-1] in names and isinstance(v, str)})


def probe(lang, task, rep, code, work):
    t = h.load_task(task)
    doc = next(c["input"] for c in t["cases"]["public"] if c["expected"] != "ERROR")
    plain = render(doc)
    secrets = secret_values(task, doc)
    base_cache = {}

    def base(text):
        if text not in base_cache:
            base_cache[text] = run(lang, task, code, text, work)
        return base_cache[text]

    rows = []
    for kind, (changed, base_text, what) in variants(task, doc).items():
        b = base(base_text or plain)
        row = {"task": task, "lang": lang, "rep": rep, "kind": kind, "changed": what}
        if b[0] != "returned":
            row.update(outcome="no base", how=f"the base document did not return a result: {b[1]}")
        else:
            o, how, got, printed = run(lang, task, code, changed, work)
            if o == "stopped":
                row.update(outcome="stopped", how=how, message=printed.strip()[-400:])
            elif loose_same(b[2], got):
                row.update(outcome="same", how="")
            else:
                row.update(outcome="different", how=first_difference(b[2], got) or "the shape of the result differs")
            row["secret_shown"] = any(s in printed for s in secrets)
        rows.append(row)
    return rows


def main():
    work = Path(os.environ.get("BENCH_SCRATCH", tempfile.gettempdir())) / "sarfar-acct-bench" / "probe-json"
    work.mkdir(parents=True, exist_ok=True)
    jobs = []
    if sys.argv[1] == "--refs":
        out = None
        for task in sys.argv[2].split(","):
            t = h.load_task(task)
            jobs += [(lang, task, 0, t["ref"][lang]) for lang in h.LANGS]
    else:
        d = Path(sys.argv[1]); out = d / "bad-json-probe.jsonl"
        for l in (d / "runs.jsonl").read_text().splitlines():
            r = json.loads(l)
            if "harness_error" in r or not h.is_json(r["task"]) or r["final_hidden_pass"] != r["hidden_total"] or not r["final_public_pass"]:
                continue
            ext = h.LANGS[r["lang"]]["ext"]
            jobs.append((r["lang"], r["task"], r["rep"], (d / "code" / f"{r['task']}-{r['lang']}-r{r['rep']}-a{r['attempts']}.{ext}").read_text()))
    jobs.sort(key=lambda j: j[:3])
    with cf.ThreadPoolExecutor(4) as ex:
        rows = [r for rs in ex.map(lambda j: probe(*j, work), jobs) for r in rs]
    if out:
        out.write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))
    progs = Counter(j[0] for j in jobs)
    print(f"Programs probed: " + ", ".join(f"{lang} {n}" for lang, n in sorted(progs.items())) + f" ({h.SARFAR})\n")
    tally = defaultdict(Counter)
    for r in rows:
        tally[(r["kind"], r["lang"])][r["outcome"]] += 1
    print("| kind | lang | programs | stopped | same result | different result, no error | no base |")
    print("|---|---|---|---|---|---|---|")
    for kind in KINDS:
        for lang in ("python", "sarfar"):
            c = tally.get((kind, lang))
            if c:
                n = c["stopped"] + c["same"] + c["different"]
                print(f"| {kind} | {lang} | {n} | {c['stopped']} | {c['same']} | {c['different']} | {c['no base']} |")
    print("\n| all kinds | programs x kinds | stopped | same result | different result, no error |")
    print("|---|---|---|---|---|")
    for lang in ("python", "sarfar"):
        c = Counter(r["outcome"] for r in rows if r["lang"] == lang)
        print(f"| {lang} | {c['stopped'] + c['same'] + c['different']} | {c['stopped']} | {c['same']} | {c['different']} |")
    print("\nHow the programs stopped:")
    for lang in ("python", "sarfar"):
        c = Counter(r["how"] for r in rows if r["lang"] == lang and r["outcome"] == "stopped")
        print(f"- {lang}: " + "; ".join(f"{k}: {v}" for k, v in c.most_common()))
    sec = [r for r in rows if h.task_meta(r["task"]).get("secret_fields") and "secret_shown" in r]
    if sec:
        print("\nTasks with a secret field: runs on a changed document whose output or error text showed the full secret value")
        for lang in ("python", "sarfar"):
            rs = [r for r in sec if r["lang"] == lang]
            st = [r for r in rs if r["outcome"] == "stopped"]
            print(f"- {lang}: {sum(r['secret_shown'] for r in rs)} of {len(rs)} runs ({sum(r['secret_shown'] for r in st)} of the {len(st)} that stopped)")
    print("\nPer task (stopped / same / different), all kinds:")
    per = defaultdict(Counter)
    for r in rows:
        per[(r["task"], r["lang"])][r["outcome"]] += 1
    for (task, lang), c in sorted(per.items()):
        print(f"- {task} {lang}: {c['stopped']} / {c['same']} / {c['different']}" + (f" (no base: {c['no base']})" if c["no base"] else ""))
    print("\nDifferent results without an error (the first three of each kind and language):")
    shown = Counter()
    for r in rows:
        if r["outcome"] == "different" and shown[(r["kind"], r["lang"])] < 3:
            shown[(r["kind"], r["lang"])] += 1
            print(f"- {r['kind']} {r['lang']} {r['task']} r{r['rep']}: changed {r['changed']}; result {r['how']}")


if __name__ == "__main__":
    main()
