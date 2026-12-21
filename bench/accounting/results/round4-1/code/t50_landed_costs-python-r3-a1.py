import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation
from fractions import Fraction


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


CENT = Decimal("0.01")


def _dec(v, what: str) -> Decimal:
    if not isinstance(v, str):
        raise ValueError(what + " must be a string")
    try:
        d = Decimal(v.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(what + " is not a number")
    if not d.is_finite():
        raise ValueError(what + " is not finite")
    return d


def _money(v, what: str) -> Decimal:
    if not isinstance(v, dict):
        raise ValueError(what + " must be an object")
    if v.get("currency") != "EUR":
        raise ValueError(what + " must be in EUR")
    return _dec(v.get("amount"), what)


def _cents_money(v, what: str) -> Decimal:
    d = _money(v, what)
    if d != d.quantize(CENT):
        raise ValueError(what + " has fractions of a cent")
    return d


def _int(v, what: str) -> int:
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(what + " must be a whole number")
    return v


def _str(v, what: str) -> str:
    if not isinstance(v, str) or not v:
        raise ValueError(what + " must be a non-empty string")
    return v


def _date(v, what: str) -> date:
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(what + " must be a date")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(what + " is not a valid date")


def _to_cents(d: Decimal) -> int:
    return int((d * 100).to_integral_value())


def _spread(total_cents: int, basis: list) -> list:
    """Spread total cents over lines by basis (Fractions); exact sum."""
    n = len(basis)
    if total_cents == 0:
        return [0] * n
    B = sum(basis, Fraction(0))
    if B <= 0:
        raise ValueError("no basis to spread a charge on")
    sign = -1 if total_cents < 0 else 1
    T = abs(total_cents)
    exact = [Fraction(T) * b / B for b in basis]
    floors = [e.numerator // e.denominator for e in exact]
    fracs = [e - f for e, f in zip(exact, floors)]
    missing = T - sum(floors)
    order = sorted(range(n), key=lambda i: (-fracs[i], i))
    for i in order[:missing]:
        floors[i] += 1
    return [sign * f for f in floors]


def landed_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `GoodsReceipt`. Return one JSON document with the
    fields of `LandedCosts`. Raise ValueError to reject the receipt."""
    def hook(pairs):
        keys = [k for k, _ in pairs]
        if len(set(keys)) != len(keys):
            raise ValueError("duplicate key")
        return dict(pairs)

    doc = json.loads(text, parse_float=Decimal, object_pairs_hook=hook)
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")

    number = _str(doc.get("receipt_number"), "receipt_number")
    arrival = _date(doc.get("arrival_date"), "arrival_date")
    pickup = _date(doc.get("pickup_date"), "pickup_date")
    free_days = _int(doc.get("free_days"), "free_days")
    if free_days < 0:
        raise ValueError("free_days must not be negative")
    fee = _cents_money(doc.get("storage_fee_per_day"), "storage_fee_per_day")
    if fee < 0:
        raise ValueError("storage fee must not be negative")
    if pickup < arrival:
        raise ValueError("pickup before arrival")

    raw_items = doc.get("items")
    if not isinstance(raw_items, list) or not raw_items:
        raise ValueError("items must be a non-empty list")
    items = []
    for r in raw_items:
        if not isinstance(r, dict):
            raise ValueError("item must be an object")
        q = _int(r.get("quantity"), "quantity")
        price = _money(r.get("unit_price"), "unit_price")
        if price < 0:
            raise ValueError("negative unit price")
        w = _dec(r.get("weight_kg"), "weight_kg")
        if w < 0:
            raise ValueError("negative weight")
        items.append(ReceiptLine(_str(r.get("item"), "item"), q, price, w))

    raw_charges = doc.get("charges")
    if not isinstance(raw_charges, list):
        raise ValueError("charges must be a list")
    charges = []
    for c in raw_charges:
        if not isinstance(c, dict):
            raise ValueError("charge must be an object")
        kind = c.get("kind")
        if kind not in ("freight", "insurance", "customs_duty", "handling"):
            raise ValueError("unknown charge kind")
        ref = c.get("reference")
        if not isinstance(ref, str):
            raise ValueError("reference must be a string")
        charges.append(Charge(kind, ref, _cents_money(c.get("amount"), "charge amount")))

    days = (pickup - arrival).days + 1
    storage = (fee * max(0, days - free_days)).quantize(CENT)

    goods = []
    for it in items:
        g = it.unit_price * it.quantity
        if g != g.quantize(CENT):
            raise ValueError("goods value has fractions of a cent")
        goods.append(g.quantize(CENT))

    weights = [Fraction(it.weight_kg) for it in items]
    values = [Fraction(g) for g in goods]
    quants = [Fraction(it.quantity) for it in items]

    totals = {"freight": 0, "insurance": 0, "customs_duty": 0, "handling": 0}
    for c in charges:
        totals[c.kind] += _to_cents(c.amount)

    n = len(items)
    line_cents = [0] * n
    plan = [
        (totals["freight"], weights),
        (_to_cents(storage), weights),
        (totals["insurance"], values),
        (totals["customs_duty"], values),
        (totals["handling"], quants),
    ]
    for total, basis in plan:
        shares = _spread(total, basis)
        for i in range(n):
            line_cents[i] += shares[i]

    lines = []
    total_charges = Decimal(0)
    total_landed = Decimal(0)
    for i, it in enumerate(items):
        ch = (Decimal(line_cents[i]) / 100).quantize(CENT)
        landed = goods[i] + ch
        unit = (landed / it.quantity).quantize(Decimal("0.0001"), rounding=ROUND_HALF_UP)
        lines.append(LandedLine(it.item, it.quantity, goods[i], ch, landed, unit))
        total_charges += ch
        total_landed += landed

    result = LandedCosts(number, storage, lines, total_charges, total_landed)

    def m(d: Decimal) -> dict:
        return {"amount": str(d.quantize(CENT)), "currency": "EUR"}

    out = {
        "receipt_number": result.receipt_number,
        "storage": m(result.storage),
        "lines": [
            {
                "item": l.item,
                "quantity": l.quantity,
                "goods_value": m(l.goods_value),
                "charges": m(l.charges),
                "landed_cost": m(l.landed_cost),
                "unit_cost": str(l.unit_cost),
            }
            for l in result.lines
        ],
        "total_charges": m(result.total_charges),
        "total_landed_cost": m(result.total_landed_cost),
    }
    return json.dumps(out)
