"""Accounting benchmark harness: the same model solves each task in SARFAR and in Python.

Usage:
  python3 -I harness.py check-refs                 # both reference solutions must pass every case
  python3 -I harness.py run --reps 3 [--tasks t01_invoice_vat,...] [--workers 4]

Each run: the model gets a language card, the spec, the required declarations and the two
public examples. Its file is run on the public examples; on a compile error, a crash or a
wrong public result it gets that feedback and tries again (at most MAX_ATTEMPTS calls). The
hidden cases are never shown to the model; they are run on every attempt for the record.

The model runs through `claude -p` in a fresh empty directory, with no tools, no MCP
servers, no setting sources, auto-memory off, and its own short system prompt.
"""
import argparse, importlib.util, concurrent.futures as cf, datetime, json, os, re, shutil, subprocess, sys, tempfile, threading, time
from decimal import Decimal, InvalidOperation
from pathlib import Path

HERE = Path(__file__).resolve().parent
SARFAR = os.environ.get("SARFAR_BIN", str(HERE.parent.parent / "target" / "release" / "sarfar"))
SARFAR_CARD = Path(os.environ.get("SARFAR_CARD", str(HERE / "cards" / "sarfar.md")))   # the card must match SARFAR_BIN
MODEL = os.environ.get("BENCH_MODEL", "claude-sonnet-5-5")   # the main runs use Sonnet 5.5
MAX_ATTEMPTS = 5
CASE_TIMEOUT = 10
SCRATCH = Path(os.environ.get("BENCH_SCRATCH", tempfile.gettempdir())) / "sarfar-acct-bench"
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


def sfr_driver(task, inp):
    return f'import "solution.sfr"\n\nmain {{\n{task_io(task).sfr_body(inp, sfr_dec)}}}\n'


def py_driver(task, inp):
    """Prints each element of the result on its own line; a ValueError prints ERROR."""
    return ("import sys\nsys.path.insert(0, sys.argv[1])\nfrom decimal import Decimal\nimport solution as S\n"
            f"try:\n    {task_io(task).py_call(inp)}\n"
            'except ValueError:\n    print("ERROR")\n    sys.exit(0)\nfor x in r:\n    print(x)\n')


def run_case(lang, task, code, case, workdir):
    """Returns (status, output) with status pass / wrong / crash."""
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
        if lang == "sarfar":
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
    return [dict(why=c["why"], **dict(zip(("status", "output"), run_case(lang, task, code, c, workdir)))) for c in cases]


# ---------- the model ----------

def prompt(lang, task, t, prev=None, feedback=None):
    L = LANGS[lang]
    card = (SARFAR_CARD if lang == "sarfar" else HERE / "cards" / f"{lang}.md").read_text()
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


def feedback_of(results, cases):
    parts = []
    for i, (r, c) in enumerate(zip(results, cases), 1):
        exp = "an error" if c["expected"] == "ERROR" else ", ".join(c["expected"])
        if r["status"] == "pass":
            parts.append(f"Example {i}: correct.")
        elif r["status"] == "wrong":
            got = ", ".join(r["output"].split()) or "(nothing)"
            parts.append(f"Example {i}: wrong result. Expected {exp}; got {got}.")
        else:
            parts.append(f"Example {i}: the program failed:\n{r['output'][-3000:]}")
    return "\n\n".join(parts)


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
             "hidden": [{"why": r["why"], "status": r["status"], "output": r["output"][-600:]} for r in hid]}
        attempts.append(a)
        if all(r["status"] == "pass" for r in pub):
            break
        prev, fb = code, feedback_of(pub, t["cases"]["public"])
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
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    outdir = Path(a.out) if a.out else HERE / "results" / f"run-{stamp}"
    (outdir / "code").mkdir(parents=True, exist_ok=True)
    (outdir / "config.json").write_text(json.dumps({"model": MODEL, "max_attempts": MAX_ATTEMPTS, "reps": a.reps,
                                                    "tasks": tasks, "langs": a.langs.split(","), "sarfar_card": SARFAR_CARD.name, "sarfar": subprocess.run([SARFAR, "--version"], capture_output=True, text=True).stdout.strip(),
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
