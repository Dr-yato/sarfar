import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP
from fractions import Fraction

CENT = Decimal("0.01")


@dataclass
class ReceiptLine:
    item: str
    quantity: int                 # pieces, above zero
    unit_price: Decimal           # EUR; purchase price; 0.00 for a free sample
    weight_kg: Decimal            # gross weight of the whole line

    def __post_init__(self):
        if self.quantity <= 0:
            raise ValueError("quantity must be above zero")


@dataclass
class Charge:
    kind: str                     # "freight", "insurance", "customs_duty" or "handling"
    reference: str                # the invoice or credit note
    amount: Decimal               # EUR; negative for a credit note


@dataclass
class GoodsReceipt:               # the document that comes in
    receipt_number: str
    arrival_date: date
    pickup_date: date
    free_days: int
    storage_fee_per_day: Decimal  # EUR
    items: list[ReceiptLine]
    charges: list[Charge]


@dataclass
class LandedLine:
    item: str
    quantity: int
    goods_value: Decimal          # EUR
    charges: Decimal              # EUR; its shares of all charges together
    landed_cost: Decimal          # EUR
    unit_cost: Decimal            # four decimal places


@dataclass
class LandedCosts:                # the document to return
    receipt_number: str
    storage: Decimal              # EUR
    lines: list[LandedLine]       # in the order of the receipt
    total_charges: Decimal        # EUR
    total_landed_cost: Decimal    # EUR


def _no_dups(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _str(v, name):
    if not isinstance(v, str) or not v:
        raise ValueError(f"{name} must be a non-empty string")
    return v


def _int(v, name):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(f"{name} must be an integer")
    return v


def _dec(v, name):
    if not isinstance(v, str):
        raise ValueError(f"{name} must be a decimal string")
    try:
        d = Decimal(v.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(f"{name} is not a number")
    if not d.is_finite():
        raise ValueError(f"{name} is not finite")
    return d


def _money(v, name):
    if not isinstance(v, dict):
        raise ValueError(f"{name} must be an amount object")
    if v.get("currency") != "EUR":
        raise ValueError(f"{name} must be in EUR")
    return _dec(v.get("amount"), name)


def _date(v, name):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(f"{name} must be YYYY-MM-DD")
    return date.fromisoformat(v)


def _cents(d: Decimal) -> int:
    return int(d.quantize(CENT, rounding=ROUND_HALF_UP).scaleb(2))


def _fmt(c: int) -> str:
    return str(Decimal(c).scaleb(-2).quantize(CENT))


def _allocate(total: int, bases: list[Fraction]) -> list[int]:
    n = len(bases)
    if total == 0:
        return [0] * n
    if any(b < 0 for b in bases):
        raise ValueError("negative basis")
    s = sum(bases)
    if s == 0:
        raise ValueError("cannot spread charge: basis is zero")
    sign = 1 if total > 0 else -1
    t = abs(total)
    exact = [Fraction(t) * b / s for b in bases]
    floors = [int(e.numerator // e.denominator) for e in exact]
    missing = t - sum(floors)
    order = sorted(range(n), key=lambda i: (-(exact[i] - floors[i]), i))
    for i in order[:missing]:
        floors[i] += 1
    return [sign * f for f in floors]


def _parse(text: str) -> GoodsReceipt:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except (json.JSONDecodeError, RecursionError) as e:
        raise ValueError(str(e))
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    free_days = _int(doc.get("free_days"), "free_days")
    if free_days < 0:
        raise ValueError("free_days negative")
    fee = _money(doc.get("storage_fee_per_day"), "storage_fee_per_day")
    if fee < 0:
        raise ValueError("fee negative")
    raw_items = doc.get("items")
    raw_charges = doc.get("charges")
    if not isinstance(raw_items, list) or not raw_items:
        raise ValueError("items must be a non-empty list")
    if not isinstance(raw_charges, list):
        raise ValueError("charges must be a list")
    items = []
    for it in raw_items:
        if not isinstance(it, dict):
            raise ValueError("bad item")
        price = _money(it.get("unit_price"), "unit_price")
        if price < 0:
            raise ValueError("unit_price negative")
        w = _dec(it.get("weight_kg"), "weight_kg")
        if w < 0:
            raise ValueError("weight negative")
        items.append(ReceiptLine(_str(it.get("item"), "item"),
                                 _int(it.get("quantity"), "quantity"), price, w))
    charges = []
    for c in raw_charges:
        if not isinstance(c, dict):
            raise ValueError("bad charge")
        amt = _money(c.get("amount"), "charge amount")
        if amt != amt.quantize(CENT):
            raise ValueError("charge amount not in whole cents")
        ref = c.get("reference")
        if not isinstance(ref, str):
            raise ValueError("reference must be a string")
        charges.append(Charge(_str(c.get("kind"), "kind"), ref, amt))
    return GoodsReceipt(_str(doc.get("receipt_number"), "receipt_number"),
                        _date(doc.get("arrival_date"), "arrival_date"),
                        _date(doc.get("pickup_date"), "pickup_date"),
                        free_days, fee, items, charges)


def landed_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `GoodsReceipt`. Return one JSON document with the
    fields of `LandedCosts`. Raise ValueError to reject the receipt."""
    r = _parse(text)
    kinds = {"freight", "insurance", "customs_duty", "handling"}
    totals = {k: 0 for k in kinds}
    for c in r.charges:
        if c.kind not in kinds:
            raise ValueError("unknown charge kind")
        totals[c.kind] += _cents(c.amount)

    days = (r.pickup_date - r.arrival_date).days
    if days < 0:
        raise ValueError("pickup before arrival")
    days += 1
    storage = _cents(Decimal(max(0, days - r.free_days)) * r.storage_fee_per_day)

    goods = [_cents(Decimal(i.quantity) * i.unit_price) for i in r.items]
    weights = [Fraction(i.weight_kg) for i in r.items]
    qtys = [Fraction(i.quantity) for i in r.items]
    values = [Fraction(g) for g in goods]

    shares = [0] * len(r.items)
    plan = [
        (totals["freight"], weights),
        (storage, weights),
        (totals["insurance"], values),
        (totals["customs_duty"], values),
        (totals["handling"], qtys),
    ]
    for total, basis in plan:
        for idx, s in enumerate(_allocate(total, basis)):
            shares[idx] += s

    lines = []
    out_lines = []
    for i, it in enumerate(r.items):
        landed = goods[i] + shares[i]
        unit = (Decimal(landed).scaleb(-2) / it.quantity).quantize(
            Decimal("0.0001"), rounding=ROUND_HALF_UP)
        lines.append(landed)
        out_lines.append({
            "item": it.item,
            "quantity": it.quantity,
            "goods_value": {"amount": _fmt(goods[i]), "currency": "EUR"},
            "charges": {"amount": _fmt(shares[i]), "currency": "EUR"},
            "landed_cost": {"amount": _fmt(landed), "currency": "EUR"},
            "unit_cost": str(unit),
        })
    total_charges = sum(shares)
    total_landed = sum(lines)
    return json.dumps({
        "receipt_number": r.receipt_number,
        "storage": {"amount": _fmt(storage), "currency": "EUR"},
        "lines": out_lines,
        "total_charges": {"amount": _fmt(total_charges), "currency": "EUR"},
        "total_landed_cost": {"amount": _fmt(total_landed), "currency": "EUR"},
    })
