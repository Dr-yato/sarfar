"""Runs every code sample and every checked statement of a SARFAR language card on the binary in SARFAR_BIN.

  SARFAR_BIN=/path/to/sarfar-0.78 python3 -I check_card.py cards/sarfar-0.78.md

1. Every ```sfr block of the card: a block with `main {` must run with exit code 0, any other block must
   pass `sarfar check`.
2. Every entry of CHECKS in cards/checks/<card name>-*.py. An entry is a dict:
     claim : the words of the card the entry checks (must be found in the card, whitespace aside)
     run   : a program with `main`; or  check: a file without `main`; or
     call  : (file text, function, arguments as JSON text) for `sarfar call`
     out   : the exact standard output expected (lines joined with \\n; trailing whitespace aside), or
     err   : a text the error output must contain (a diagnostic id such as "SFR-E0117"), with a
             non-zero exit code;  code: the exit code expected (default 0 with `out`, non-zero with `err`).
   A claim may have several entries. Prints one line per failure and a summary; exit code 1 on any failure."""
import importlib.util, os, re, subprocess, sys, tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BIN = os.environ.get("SARFAR_BIN", str(HERE.parent.parent / "target" / "release" / "sarfar"))
card = Path(sys.argv[1]).resolve()
text = card.read_text()
flat = " ".join(text.split())
tmp = Path(tempfile.mkdtemp(dir=os.environ.get("BENCH_SCRATCH")))
bad = 0


def sarfar(args, src, extra=None):
    d = Path(tempfile.mkdtemp(dir=tmp))
    (d / "a.sfr").write_text(src)
    for name, body in (extra or {}).items():
        (d / name).write_text(body)
    return subprocess.run([BIN] + args, cwd=d, capture_output=True, text=True, timeout=30)


def fail(what, detail):
    global bad
    bad += 1
    print(f"FAIL {what}\n     {detail.strip()[:600]}")


blocks = re.findall(r"```sfr\n(.*?)```", text, re.S)
for i, b in enumerate(blocks, 1):
    p = sarfar(["run", "a.sfr"] if re.search(r"^main \{", b, re.M) else ["check", "a.sfr"], b)
    if p.returncode != 0:
        fail(f"code block {i} of the card", p.stdout + p.stderr)

n = 0
claims = set()
for f in sorted((HERE / "cards" / "checks").glob(card.stem + "-*.py")):
    spec = importlib.util.spec_from_file_location(f.stem.replace("-", "_").replace(".", "_"), f)
    m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
    for c in m.CHECKS:
        n += 1
        claim = " ".join(c["claim"].split())
        claims.add(claim)
        what = f"{f.name}: {claim[:90]}"
        if claim not in flat:
            fail(what, "these words are not in the card")
            continue
        if "run" in c:
            p = sarfar(["run", "a.sfr"], c["run"])
        elif "check" in c:
            p = sarfar(["check", "a.sfr"], c["check"])
        else:
            src, fn, args = c["call"]
            p = sarfar(["call", "a.sfr", fn, "--args-file", "args.json"], src, {"args.json": args})
        if "out" in c:
            want = c.get("code", 0)
            if p.returncode != want or p.stdout.rstrip() != c["out"].rstrip():
                fail(what, f"exit code {p.returncode} (expected {want}); output:\n{p.stdout}{p.stderr}")
        else:
            code_ok = p.returncode == c["code"] if "code" in c else p.returncode != 0
            if not code_ok or c["err"] not in p.stdout + p.stderr:
                fail(what, f"expected an error with {c['err']!r}, exit code {c.get('code', 'not 0')}; got exit code {p.returncode}:\n{p.stdout}{p.stderr}")
print(f"{card.name} on {subprocess.run([BIN, '--version'], capture_output=True, text=True).stdout.strip()}: "
      f"{len(blocks)} code blocks, {n} checks of {len(claims)} statements, {bad} failed")
sys.exit(1 if bad else 0)
