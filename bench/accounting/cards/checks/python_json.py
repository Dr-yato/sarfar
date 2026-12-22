"""Checks of the section "json: reading and writing documents" of cards/python.md on this Python:
  python3 -I cards/checks/python_json.py
Every assert is one statement of the card. Prints the Python version and "ok"."""
import dataclasses, json, sys
from datetime import date, timedelta
from decimal import Decimal, InvalidOperation

text = '{"net": {"amount": "19.99", "currency": "EUR"}, "issued": "2026-12-15", "x": 0.1, "y": 1234567.89, "e": 1e2, "n": 3, "a": 1, "a": 2, "z": null, "extra": true}'

# the code sample of the card
doc = json.loads(text, parse_float=Decimal)
net = Decimal(doc["net"]["amount"])
issued = date.fromisoformat(doc["issued"])
due = issued + timedelta(days=30)
out = json.dumps({"net": {"amount": str(net), "currency": "EUR"}, "due": due.isoformat(), "items": 3})
assert out == '{"net": {"amount": "19.99", "currency": "EUR"}, "due": "2027-01-14", "items": 3}'

# json.loads gives dict, list, str, int, float, bool and None; int without a point; float by default
d = json.loads(text)
assert type(d) is dict and type(d["net"]["amount"]) is str and type(d["n"]) is int and type(d["x"]) is float
assert type(d["e"]) is float and d["z"] is None and d["extra"] is True and type(json.loads("[1]")) is list
assert d["x"] + 0.2 != 0.3 and Decimal(d["y"]) != Decimal("1234567.89") and Decimal(d["x"]) != Decimal("0.1")
# with parse_float=Decimal every digit as written
assert doc["x"] == Decimal("0.1") and doc["y"] == Decimal("1234567.89") and str(doc["y"]) == "1234567.89" and type(doc["e"]) is Decimal
assert type(doc["n"]) is int

# only checks that the text is JSON
try:
    json.loads("{not json}"); raise SystemExit("accepted")
except json.JSONDecodeError as e:
    assert isinstance(e, ValueError)
assert "extra" in d                                   # an unknown key stays unnoticed
try:
    d["missing"]; raise SystemExit("no KeyError")
except KeyError:
    pass
assert d.get("missing") is None
assert d["a"] == 2                                    # a key written twice keeps the last value
seen = []
json.loads('{"a": 1, "a": 2}', object_pairs_hook=lambda pairs: seen.append(pairs) or dict(pairs))
assert seen == [[("a", 1), ("a", 2)]]                 # the hook gets every pair as a list
t = json.loads('{"q1": "2", "q2": 2.0, "q3": true}')
assert t["q1"] == "2" and type(t["q2"]) is float and t["q3"] is True and isinstance(True, int)

# Decimal
try:
    Decimal("abc"); raise SystemExit("accepted")
except InvalidOperation as e:
    assert not isinstance(e, ValueError)
h = Decimal("12.505")
assert h.as_tuple().exponent == -3 and not (h == h.quantize(Decimal("0.01")))
assert str(Decimal(0.1)).startswith("0.1000000000000000055511151231257827")

# json.dumps
assert json.dumps({"a": [1, "x", 1.5, True, None]}) == '{"a": [1, "x", 1.5, true, null]}'


@dataclasses.dataclass
class P:
    n: int
    d: Decimal


for bad in (Decimal("1.0"), date(2026, 1, 1), P(1, Decimal("1"))):
    try:
        json.dumps({"v": bad}); raise SystemExit("accepted")
    except TypeError:
        pass
assert str(Decimal("5")) == "5" and str(Decimal("5").quantize(Decimal("0.01"))) == "5.00"
assert dataclasses.asdict(P(1, Decimal("2.50"))) == {"n": 1, "d": Decimal("2.50")}
assert json.dumps(float(Decimal("0.10"))) == "0.1"    # float(d) loses the places (and the exactness)

# dates
try:
    date.fromisoformat("2026-02-30"); raise SystemExit("accepted")
except ValueError:
    pass
assert date.fromisoformat("20261215") == date(2026, 12, 15)
assert (date(2026, 3, 1) - date(2026, 2, 1)).days == 28 and date(2026, 1, 5).isoformat() == "2026-01-05"
print(sys.version.split()[0], "ok")
