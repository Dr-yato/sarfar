"""Accounting benchmark harness: the same model solves each task in SARFAR and in Python.

Usage:
  python3 -I harness.py check-refs                 # both reference solutions must pass every case
  python3 -I harness.py run --reps 3 [--tasks t01_invoice_vat,...] [--workers 4]

Each run: the model gets a language card, the spec, the required declarations and the two
public examples. Its file is run on the public examples; on a compile error, a crash or a
wrong public result it gets that feedback and tries again (at most MAX_ATTEMPTS calls). The
hidden cases are never shown to the model; they are run on every attempt for the record.

Two ways of calling a solution (meta.json, "mode"):
  lines (t01 to t40): a small test program builds the values, calls the function and prints lines.
  json  (t41 onward): the function receives ONE JSON document and returns ONE JSON document.
        SARFAR: `sarfar call solution.sfr FUNCTION --args-file document.json`; the solution has one
        `@entry` function whose parameters are the document's fields; exit code 0 is a result, 4 the
        `Err` of a `Result` (compared as ERROR), anything else a crash.
        Python: `FUNCTION(text: str) -> str`; a ValueError is compared as ERROR.
        Results are compared as parsed JSON (see same_json).

The model runs through `claude -p` in a fresh empty directory, with no tools, no MCP
servers, no setting sources, auto-memory off, and its own short system prompt.
"""
import argparse, importlib.util, concurrent.futures as cf, datetime, json, os, re, shutil, subprocess, sys, tempfile, threading, time
from decimal import Decimal, InvalidOperation
from pathlib import Path

HERE = Path(__file__).resolve().parent
SARFAR = os.environ.get("SARFAR_BIN", str(HERE.parent.parent / "target" / "release" / "sarfar"))
SARFAR_CARD = Path(os.environ.get("SARFAR_CARD", str(HERE / "cards" / "sarfar.md")))   # the card must match SARFAR_BIN
PYTHON_CARD = Path(os.environ.get("PYTHON_CARD", str(HERE / "cards" / "python.md")))
MODEL = os.environ.get("BENCH_MODEL", "claude-sonnet-5-5")   # the main runs use Sonnet 5.5
MAX_ATTEMPTS = 5
CASE_TIMEOUT = 10
SCRATCH = Path(os.environ.get("BENCH_SCRATCH", tempfile.gettempdir())) / f"sarfar-acct-bench-{os.getpid()}"   # one for each harness, so that two can run side by side
LANGS = {"sarfar": {"name": "SARFAR", "ext": "sfr", "fence": "sfr"},
         "python": {"name": "Python", "ext": "py", "fence": "python"}}

SYSTEM = ("You are writing one source file to a specification. Reply with only the complete file "
          "in a single fenced code block.")


# ---------- drivers: one small program per case ----------

def sfr_dec(s):
    return f"{s}d"


def task_io(task):
    spec = importlib.util.spec_from_file_location(f"io_{task}", HERE / "tasks" / task / "io.py")
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


_META = {}


def task_meta(task):
    if task not in _META:
        _META[task] = json.loads((HERE / "tasks" / task / "meta.json").read_text())
    return _META[task]


RULES_REFUSE = {
    "sarfar": "A request that must be refused is refused by the declarations before your code runs, or by your code: return `Result.Err` with any message, where the function returns a `Result`. ",
    "python": "A request that must be refused is refused by a `ValueError` with any message, from the given checks or from your code. "}


def card_of(lang):
    return SARFAR_CARD if lang == "sarfar" else PYTHON_CARD


def is_rules(task):
    """A task of round 5: rules in the declarations, and hidden tests in two groups."""
    return task_meta(task).get("suite") == "rules"


def is_json(task):
    return task_meta(task).get("mode") == "json"


def doc_text(inp):
    """The document as it is handed to a solution: one JSON object, keys in the order of the case."""
    return json.dumps(inp, indent=1, ensure_ascii=False)


PY_JSON_DRIVER = ("import sys\nsys.path.insert(0, sys.argv[1])\nimport solution as S\n"
                  "text = open(sys.argv[2], encoding='utf-8').read()\n"
                  "try:\n    out = S.{fn}(text)\n"
                  'except ValueError:\n    print("ERROR")\n    sys.exit(0)\n'
                  "sys.stdout.write(out)\n")

_NUM = re.compile(r"-?\d+(\.\d+)?")


def same_json(got, exp):
    """Parsed JSON against parsed JSON. Objects: the same keys (any order). Arrays: the same length and
    order. Strings: equal, or both written as plain decimal numbers and equal as exact decimals, so the
    amount "8" equals "8.00". Numbers: the expected documents hold only integers; the result must hold
    an integer written without a point or an exponent (2.0 and "2" are not 2). true, false and null as
    they are. A number is never equal to a string: the declared shapes write amounts as strings."""
    if isinstance(exp, dict):
        return isinstance(got, dict) and got.keys() == exp.keys() and all(same_json(got[k], exp[k]) for k in exp)
    if isinstance(exp, list):
        return isinstance(got, list) and len(got) == len(exp) and all(same_json(g, e) for g, e in zip(got, exp))
    if isinstance(exp, bool) or exp is None:
        return got is exp
    if isinstance(exp, str):
        if not isinstance(got, str):
            return False
        if got == exp:
            return True
        return bool(_NUM.fullmatch(got) and _NUM.fullmatch(exp)) and Decimal(got) == Decimal(exp)
    if isinstance(exp, int):
        return isinstance(got, int) and not isinstance(got, bool) and got == exp
    return False


def parse_result(text):
    """The result document; numbers with a point or an exponent stay Decimal so they never equal an int."""
    return json.loads(text, parse_float=Decimal)


def run_json_case(lang, task, code, case, workdir, raw=False):
    """Returns (status, output). status: pass / wrong / crash; with raw=True the status is
    returned / error / crash and nothing is compared (used by the bad-data probe)."""
    fn = task_meta(task)["function"]
    d = Path(tempfile.mkdtemp(dir=workdir))
    try:
        (d / "document.json").write_text(case["text"] if "text" in case else doc_text(case["input"]), encoding="utf-8")
        if lang == "sarfar":
            (d / "solution.sfr").write_text(code)
            cmd = [SARFAR, "call", "solution.sfr", fn, "--args-file", "document.json"]
        else:
            (d / "solution.py").write_text(code)
            (d / "driver.py").write_text(PY_JSON_DRIVER.format(fn=fn))
            cmd = [sys.executable, "-I", "driver.py", str(d), "document.json"]
        try:
            p = subprocess.run(cmd, cwd=d, capture_output=True, text=True, timeout=CASE_TIMEOUT)
        except subprocess.TimeoutExpired:
            return "crash", f"timed out after {CASE_TIMEOUT} s"
        rules = is_rules(task)
        if lang == "sarfar" and p.returncode == 4:     # the function returned the Err of its Result
            out, rc = "ERROR", 0
        elif rules and lang == "sarfar" and p.returncode == 5 and "SFR-E0122" in p.stderr:   # arguments or a `requires` refused
            out, rc = "ERROR", 0
        else:
            out, rc = p.stdout, p.returncode
        if rc != 0:
            return "crash", p.stdout + p.stderr
        if out.strip() == "ERROR":
            if raw:
                return "error", "ERROR"
            if rules and case["expected"] != "ERROR":   # refused a good request: somebody notices (PLAN-ROUND5.md)
                return "crash", "refused a request that is in order:\n" + (p.stderr or p.stdout)
            return ("pass" if case["expected"] == "ERROR" else "wrong"), "ERROR"
        try:
            got = parse_result(out)
        except ValueError:
            return "crash", "the result is not one JSON document:\n" + out[-1500:]
        if lang == "sarfar" and task_meta(task).get("rejects"):   # `sarfar call` writes a Result as {"Ok":{"value":...}}
            if not (isinstance(got, dict) and set(got) == {"Ok"} and isinstance(got["Ok"], dict) and set(got["Ok"]) == {"value"}):
                return "crash", "expected the JSON of a Result, {\"Ok\":{\"value\":...}}:\n" + out[-1500:]
            got = got["Ok"]["value"]
            out = json.dumps(got, default=str)
        if raw:
            return "returned", json.dumps(got, default=str, sort_keys=True)
        return ("pass" if case["expected"] != "ERROR" and same_json(got, case["expected"]) else "wrong"), out
    finally:
        shutil.rmtree(d, ignore_errors=True)


def sfr_driver(task, inp):
    return f'import "solution.sfr"\n\nmain {{\n{task_io(task).sfr_body(inp, sfr_dec)}}}\n'


def py_driver(task, inp):
    """Prints each element of the result on its own line; a ValueError prints ERROR."""
    return ("import sys\nsys.path.insert(0, sys.argv[1])\nfrom decimal import Decimal\nimport solution as S\n"
            f"try:\n    {task_io(task).py_call(inp)}\n"
            'except ValueError:\n    print("ERROR")\n    sys.exit(0)\nfor x in r:\n    print(x)\n')


def run_case(lang, task, code, case, workdir):
    """Returns (status, output) with status pass / wrong / crash."""
    if is_json(task):
        return run_json_case(lang, task, code, case, workdir)
    d = Path(tempfile.mkdtemp(dir=workdir))
    try:
        if lang == "sarfar":
            (d / "solution.sfr").write_text(code)
            (d / "main.sfr").write_text(sfr_driver(task, case["input"]))
            cmd = [SARFAR, "run", "main.sfr"]
        else:
            (d / "solution.py").write_text(code)
            (d / "driver.py").write_text(py_driver(task, case["input"]))
            cmd = [sys.executable, "-I", "driver.py", str(d)]
        try:
            p = subprocess.run(cmd, cwd=d, capture_output=True, text=True, timeout=CASE_TIMEOUT)
        except subprocess.TimeoutExpired:
            return "crash", f"timed out after {CASE_TIMEOUT} s"
        out = p.stdout + (p.stderr if p.returncode else "")
        if p.returncode != 0:
            return "crash", out
        return ("pass" if same(p.stdout, case["expected"]) else "wrong"), p.stdout
    finally:
        shutil.rmtree(d, ignore_errors=True)


def compiles(lang, task, code, case, workdir):
    """True when the file passes the compiler's checks (SARFAR) or parses (Python), before any case is run."""
    d = Path(tempfile.mkdtemp(dir=workdir))
    try:
        if lang == "sarfar" and is_json(task):
            (d / "solution.sfr").write_text(code)
            cmd = [SARFAR, "check", "solution.sfr"]
        elif lang == "sarfar":
            (d / "solution.sfr").write_text(code)
            (d / "main.sfr").write_text(sfr_driver(task, case["input"]))
            cmd = [SARFAR, "check", "main.sfr"]
        else:
            (d / "solution.py").write_text(code)
            cmd = [sys.executable, "-I", "-c", "import ast,sys; ast.parse(open(sys.argv[1]).read())", "solution.py"]
        try:
            return subprocess.run(cmd, cwd=d, capture_output=True, text=True, timeout=CASE_TIMEOUT).returncode == 0
        except subprocess.TimeoutExpired:
            return False
    finally:
        shutil.rmtree(d, ignore_errors=True)


def same(stdout, expected):
    got = [l.strip() for l in stdout.strip().splitlines()] if stdout.strip() else []
    exp = ["ERROR"] if expected == "ERROR" else [str(x) for x in expected]
    if len(got) != len(exp):
        return False
    for gl, el in zip(got, exp):
        gt, et = gl.split(), el.split()
        if len(gt) != len(et):
            return False
        for g, e in zip(gt, et):
            if g == e:
                continue
            try:
                if Decimal(g) != Decimal(e):
                    return False
            except InvalidOperation:
                return False
    return True


def load_task(task):
    t = HERE / "tasks" / task
    return {"spec": (t / "spec.md").read_text(), "cases": json.loads((t / "cases.json").read_text()),
            "sig": {"sarfar": (t / "sig.sfr").read_text(), "python": (t / "sig.py").read_text()},
            "ref": {"sarfar": (t / "ref.sfr").read_text(), "python": (t / "ref.py").read_text()}}


def evaluate(lang, task, code, cases, workdir):
    return [dict(why=c["why"], group=c.get("group", "business"), **dict(zip(("status", "output"), run_case(lang, task, code, c, workdir)))) for c in cases]


# ---------- the model ----------

def show(expected):
    return "an error" if expected == "ERROR" else json.dumps(expected, ensure_ascii=False)


def pretty(v, ind=0, width=100):
    """JSON for the prompt: a value that fits in `width` characters stays on one line."""
    one = json.dumps(v, ensure_ascii=False)
    if len(one) + ind <= width or not isinstance(v, (dict, list)) or not v:
        return one
    pad = " " * (ind + 2)
    if isinstance(v, dict):
        items = [f"{pad}{json.dumps(k, ensure_ascii=False)}: {pretty(x, ind + 2, width)}" for k, x in v.items()]
        return "{\n" + ",\n".join(items) + "\n" + " " * ind + "}"
    return "[\n" + ",\n".join(pad + pretty(x, ind + 2, width) for x in v) + "\n" + " " * ind + "]"


def json_examples(t):
    """The two public cases as documents, the same text for both languages."""
    out = ["## The example documents\n"]
    for i, c in enumerate(t["cases"]["public"], 1):
        res = "the request is rejected (an error)" if c["expected"] == "ERROR" else "```json\n" + pretty(c["expected"]) + "\n```"
        out.append(f"Example {i}, the document that comes in:\n\n```json\n{c['text'].rstrip() if 'text' in c else pretty(c['input'])}\n```\n\nExample {i}, the result:\n\n{res}\n")
    return "\n".join(out)


def json_prompt(lang, task, t, prev=None, feedback=None):
    L = LANGS[lang]
    fn = task_meta(task)["function"]
    card = card_of(lang).read_text()
    extra = "and types " if lang == "sarfar" else ", classes "
    if lang == "sarfar":
        how = (f"The file is saved as `solution.sfr`. A test program calls it with `sarfar call solution.sfr {fn} --args-file document.json`: "
               f"the fields of the document are the arguments of `{fn}`, and what it returns is written as the result document. "
               + (RULES_REFUSE["sarfar"] if is_rules(task) else "When the request must be rejected, return `Result.Err` with any message. " if task_meta(task).get("rejects") else "")
               + "Do not write a `main` block.")
    else:
        how = (f"The file is saved as `solution.py`. A test program calls `{fn}(text)` with the document as one string "
               f"and reads the string it returns as the result document. "
               + (RULES_REFUSE["python"] if is_rules(task) else "When the request must be rejected, raise `ValueError` with any message. " if task_meta(task).get("rejects") else "")
               + "Do not write code that runs on import (no tests, no `if __name__ == ...`).")
    given = ("The rules in the declarations are checked on every call. Keep every one of them as it is. " if is_rules(task) else "")
    p = (f"You will write a {L['name']} function to a specification. It receives one JSON document from an ERP system and returns one JSON document.\n\n"
         f"# {L['name']} reference\n\n{card}\n\n"
         f"# Specification\n\n{t['spec'].rstrip()}\n\n{json_examples(t)}\n# Required declarations\n\n"
         f"Your file must contain these declarations exactly as written, with the function body filled in. "
         f"{given}You may add helper functions {extra}and imports.\n\n```{L['fence']}\n{t['sig'][lang]}```\n\n"
         f"{how}\n\nReply with the complete file in one fenced code block.\n")
    if prev is not None:
        p += (f"\n# Your previous file\n\n```{L['fence']}\n{prev}\n```\n\n# What happened when the examples were run\n\n"
              f"{feedback}\n\nFix the file. Reply with the complete corrected file in one fenced code block.\n")
    return p


def prompt(lang, task, t, prev=None, feedback=None):
    if is_json(task):
        return json_prompt(lang, task, t, prev, feedback)
    L = LANGS[lang]
    card = card_of(lang).read_text()
    extra = "and types " if lang == "sarfar" else ", classes "
    no_main = "Do not write a `main` block." if lang == "sarfar" else "Do not write code that runs on import (no tests, no `if __name__ == ...`)."
    p = (f"You will write a {L['name']} function to a specification.\n\n# {L['name']} reference\n\n{card}\n\n"
         f"# Specification\n\n{t['spec']}\n\n# Required declarations\n\n"
         f"Your file must contain these declarations exactly as written, with the function body filled in. "
         f"You may add helper functions {extra}and imports.\n\n```{L['fence']}\n{t['sig'][lang]}```\n\n"
         f"The file is saved as `solution.{L['ext']}` and called by a test program. {no_main}\n\n"
         "Reply with the complete file in one fenced code block.\n")
    if prev is not None:
        p += (f"\n# Your previous file\n\n```{L['fence']}\n{prev}\n```\n\n# What happened when the examples were run\n\n"
              f"{feedback}\n\nFix the file. Reply with the complete corrected file in one fenced code block.\n")
    return p


def call_model(text, workdir):
    empty = Path(tempfile.mkdtemp(dir=workdir, prefix="empty-"))
    env = dict(os.environ, CLAUDE_CODE_DISABLE_AUTO_MEMORY="1")
    cmd = ["claude", "-p", "--model", MODEL, "--tools", "", "--strict-mcp-config", "--setting-sources", "",
           "--no-session-persistence", "--exclude-dynamic-system-prompt-sections",
           "--system-prompt", SYSTEM, "--output-format", "json"]
    try:
        for wait in (0, 60, 300, 900):   # a failed call (rate limit, network) is retried, not counted as an attempt
            time.sleep(wait)
            try:
                p = subprocess.run(cmd, input=text, cwd=empty, env=env, capture_output=True, text=True, timeout=900)
                m = json.loads(p.stdout)
            except (subprocess.TimeoutExpired, json.JSONDecodeError) as e:
                m = {"is_error": True, "result": repr(e)}
            if not m.get("is_error"):
                break
        else:
            raise RuntimeError(f"model call failed: {str(m.get('result'))[:300]}")
    finally:
        leftovers = list(empty.iterdir())
        shutil.rmtree(empty, ignore_errors=True)
    u = m.get("usage") or {}
    return {"text": m.get("result") or "", "is_error": m.get("is_error"),
            "models": list((m.get("modelUsage") or {}).keys()),
            "in": u.get("input_tokens", 0) + u.get("cache_creation_input_tokens", 0) + u.get("cache_read_input_tokens", 0),
            "out": u.get("output_tokens", 0), "cost": m.get("total_cost_usd") or 0.0,
            "files_written": [x.name for x in leftovers]}


def extract(text, fence):
    blocks = re.findall(r"```[^\n]*\n(.*?)```", text, re.S)
    return max(blocks, key=len) if blocks else text


def feedback_of(results, cases, as_json=False):
    parts = []
    for i, (r, c) in enumerate(zip(results, cases), 1):
        exp = "an error" if c["expected"] == "ERROR" else show(c["expected"]) if as_json else ", ".join(c["expected"])
        if r["status"] == "pass":
            parts.append(f"Example {i}: correct.")
        elif r["status"] == "wrong":
            got = (r["output"].strip() if as_json else ", ".join(r["output"].split())) or "(nothing)"
            got = "an error" if as_json and got == "ERROR" else got
            parts.append(f"Example {i}: wrong result. Expected {exp}; got {got}.")
        else:
            parts.append(f"Example {i}: the program failed:\n{r['output'][-3000:]}")
    return "\n\n".join(parts)


def caught(output):
    """A rule about the result stopped the program: a broken `ensures` or `invariant`, or `CheckFailed`."""
    return "SFR-E0105" in output or "CheckFailed" in output


def check_freeze():
    """Every file that FREEZE-ROUND5.txt lists still has its hash."""
    import hashlib
    listed = HERE / "FREEZE-ROUND5.txt"
    if not listed.exists():
        sys.exit("FREEZE-ROUND5.txt is missing: round 5 runs only on frozen tasks (PLAN-ROUND5.md)")
    for line in listed.read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        want, name = line.split("  ", 1)
        file = Path(SARFAR) if name == "SARFAR_BIN" else HERE / name
        if not file.is_file() or hashlib.sha256(file.read_bytes()).hexdigest() != want:
            sys.exit(f"{name} is not as it was frozen: nothing was run")


def one_run(lang, task, rep, outdir):
    t = load_task(task)
    work = SCRATCH / f"{task}-{lang}-{rep}"
    shutil.rmtree(work, ignore_errors=True); work.mkdir(parents=True)
    attempts, prev, fb = [], None, None
    for n in range(1, MAX_ATTEMPTS + 1):
        m = call_model(prompt(lang, task, t, prev, fb), work)
        code = extract(m["text"], LANGS[lang]["fence"])
        pub = evaluate(lang, task, code, t["cases"]["public"], work)
        hid = evaluate(lang, task, code, t["cases"]["hidden"], work)
        (outdir / "code" / f"{task}-{lang}-r{rep}-a{n}.{LANGS[lang]['ext']}").write_text(code)
        a = {"n": n, "in": m["in"], "out": m["out"], "cost": m["cost"], "models": m["models"],
             "files_written": m["files_written"], "model_error": m["is_error"],
             "compiles": compiles(lang, task, code, t["cases"]["public"][0], work),
             "public": [r["status"] for r in pub], "public_output": [r["output"][-1500:] for r in pub],
             "hidden": [{"why": r["why"], "group": r["group"], "caught": r["status"] == "crash" and caught(r["output"]), "status": r["status"], "output": r["output"][-600:]} for r in hid]}
        attempts.append(a)
        if all(r["status"] == "pass" for r in pub):
            break
        prev, fb = code, feedback_of(pub, t["cases"]["public"], is_json(task))
    last = attempts[-1]
    hs = [h["status"] for h in last["hidden"]]
    rec = {"task": task, "lang": lang, "rep": rep, "attempts": len(attempts),
           "first_try_pass": all(h["status"] == "pass" for h in attempts[0]["hidden"]) and all(s == "pass" for s in attempts[0]["public"]),
           "final_public_pass": all(s == "pass" for s in last["public"]),
           "final_hidden_pass": hs.count("pass"), "final_hidden_wrong": hs.count("wrong"),
           "final_hidden_crash": hs.count("crash"), "hidden_total": len(hs),
           "silent_wrong": all(s == "pass" for s in last["public"]) and hs.count("wrong") > 0,
           "tokens_in": sum(a["in"] for a in attempts), "tokens_out": sum(a["out"] for a in attempts),
           "cost_usd": round(sum(a["cost"] for a in attempts), 6), "attempt_log": attempts}
    shutil.rmtree(work, ignore_errors=True)
    return rec


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["check-refs", "run"])
    ap.add_argument("--reps", type=int, default=3)
    ap.add_argument("--tasks", default=",".join(sorted(x.name for x in (HERE / "tasks").iterdir() if x.is_dir())))
    ap.add_argument("--workers", type=int, default=4)
    ap.add_argument("--out", default=None)
    ap.add_argument("--langs", default=",".join(LANGS))
    a = ap.parse_args()
    tasks = a.tasks.split(",")
    SCRATCH.mkdir(parents=True, exist_ok=True)
    if a.cmd == "check-refs":
        bad = 0
        for task in tasks:
            t = load_task(task)
            for lang in LANGS:
                res = evaluate(lang, task, t["ref"][lang], t["cases"]["public"] + t["cases"]["hidden"], SCRATCH)
                for r in res:
                    if r["status"] != "pass":
                        bad += 1
                        print(f"FAIL {task} {lang} {r['why']}: {r['status']} {r['output'][:400]}")
                print(f"{task} {lang}: {sum(r['status'] == 'pass' for r in res)}/{len(res)}")
        sys.exit(1 if bad else 0)
    if any(is_rules(task) for task in tasks):
        if (SARFAR_CARD.name, PYTHON_CARD.name) != ("sarfar-0.91.md", "python-5.md"):
            sys.exit("round 5 uses SARFAR_CARD=cards/sarfar-0.91.md and PYTHON_CARD=cards/python-5.md")
        check_freeze()
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    outdir = Path(a.out) if a.out else HERE / "results" / f"run-{stamp}"
    (outdir / "code").mkdir(parents=True, exist_ok=True)
    (outdir / "config.json").write_text(json.dumps({"model": MODEL, "max_attempts": MAX_ATTEMPTS, "reps": a.reps,
                                                    "tasks": tasks, "langs": a.langs.split(","), "sarfar_card": SARFAR_CARD.name, "python_card": PYTHON_CARD.name, "sarfar": subprocess.run([SARFAR, "--version"], capture_output=True, text=True).stdout.strip(),
                                                    "python": sys.version.split()[0]}, indent=1))
    jobs = [(lang, task, rep) for rep in range(1, a.reps + 1) for task in tasks for lang in a.langs.split(",")]
    if (outdir / "runs.jsonl").exists():   # resume: keep finished runs, redo the ones that hit a harness error
        old = [json.loads(l) for l in (outdir / "runs.jsonl").read_text().splitlines() if l.strip()]
        good = [r for r in old if "harness_error" not in r]
        (outdir / "runs.jsonl").write_text("".join(json.dumps(r) + "\n" for r in good))
        done = {(r["lang"], r["task"], r["rep"]) for r in good}
        jobs = [j for j in jobs if j not in done]
        print(f"resuming: {len(done)} runs kept, {len(jobs)} to do", flush=True)
    lock = threading.Lock()
    with cf.ThreadPoolExecutor(a.workers) as ex, open(outdir / "runs.jsonl", "a") as f:
        futs = {ex.submit(one_run, lang, task, rep, outdir): (lang, task, rep) for lang, task, rep in jobs}
        for fu in cf.as_completed(futs):
            try:
                rec = fu.result()
            except Exception as e:  # record and keep going
                lang, task, rep = futs[fu]
                rec = {"task": task, "lang": lang, "rep": rep, "harness_error": repr(e)}
            with lock:
                f.write(json.dumps(rec) + "\n"); f.flush()
                print(f"{rec['task']} {rec['lang']} r{rec['rep']}: " + (rec.get("harness_error") or
                      f"attempts={rec['attempts']} first_try={rec['first_try_pass']} hidden={rec['final_hidden_pass']}/{rec['hidden_total']} "
                      f"wrong={rec['final_hidden_wrong']} crash={rec['final_hidden_crash']} silent_wrong={rec['silent_wrong']} "
                      f"tokens={rec['tokens_in']}+{rec['tokens_out']} ${rec['cost_usd']}"), flush=True)
    print(outdir)


if __name__ == "__main__":
    main()
