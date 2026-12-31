"""Builds cases.json of the tasks of round 5 (suite `rules`) from tasks/<id>/gen.py and the Python reference.

  python3 -I make_rules_cases.py [t51_x ...]     # default: every task of the suite

gen.py defines three lists of rows; the first two groups name the rules a row checks:
  PUBLIC   = [(why, document), ...]              three, one of them refused
  BUSINESS = [(why, [rule ids], document), ...]  at least 14
  BAD      = [(kind, why, document), ...]        at least 6; every one must be refused
A document is a dict, or a str: the text exactly as it is handed over (for a key written twice).
The expected result is what ref.py returns, and "ERROR" for a ValueError. Any other exception stops the build."""
import importlib.util, json, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def load(task, name):
    spec = importlib.util.spec_from_file_location(f"{task}_{name}", HERE / "tasks" / task / f"{name}.py")
    m = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = m   # dataclasses look their module up
    spec.loader.exec_module(m)
    return m


def build(task):
    meta = json.loads((HERE / "tasks" / task / "meta.json").read_text())
    ref, gen = load(task, "ref"), load(task, "gen")

    def case(document, **more):
        text = document if isinstance(document, str) else json.dumps(document, indent=1, ensure_ascii=False)
        try:
            expected = json.loads(getattr(ref, meta["function"])(text))
        except ValueError:
            expected = "ERROR"
        return {**more, **({"text": text} if isinstance(document, str) else {"input": document}), "expected": expected}

    public = [case(d, why=why) for why, d in gen.PUBLIC]
    business = [case(d, why=why, group="business", rules=rules) for why, rules, d in gen.BUSINESS]
    bad = [case(d, why=why, group="bad", kind=kind) for kind, why, d in gen.BAD]
    assert len(public) == 3 and sum(c["expected"] == "ERROR" for c in public) == 1, f"{task}: three public examples, one refused"
    assert len(business) >= 14 and len(bad) >= 6, f"{task}: too few hidden tests"
    accepted = [c["why"] for c in bad if c["expected"] != "ERROR"]
    assert not accepted, f"{task}: the reference accepts bad input: {accepted}"
    (HERE / "tasks" / task / "cases.json").write_text(json.dumps({"public": public, "hidden": business + bad}, indent=1, ensure_ascii=False) + "\n")
    print(f"{task}: {len(business)} business, {len(bad)} bad input")


sys.dont_write_bytecode = True
names = sys.argv[1:] or sorted(d.name for d in (HERE / "tasks").iterdir()
                               if (d / "meta.json").exists() and json.loads((d / "meta.json").read_text())["suite"] == "rules")
for name in names:
    build(name)
