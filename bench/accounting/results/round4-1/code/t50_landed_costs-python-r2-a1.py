import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP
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
KINDS = {"freight", "insurance", "customs_duty", "handling"}


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _dec(s, what: str) -> Decimal:
    if not isinstance(s, str):
        raise ValueError(what + " must be a string")
    try:
        d = Decimal(s.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(what + " invalid")
    if not d.is_finite():
        raise ValueError(what + " invalid")
    return d


def _money(o, what: str) -> Decimal:
    if not isinstance(o, dict):
        raise ValueError(what + " must be an object")
    if o.get("currency") != "EUR":
        raise ValueError(what + " currency must be EUR")
    d = _dec(o.get("amount"), what)
    if d != d.quantize(CENT):
        raise ValueError(what + " has more than 2 decimals")
    return d


def _str(v, what: str) -> str:
    if not isinstance(v, str) or not v:
        raise ValueError(what + " must be a non-empty string")
    return v


def _int(v, what: str) -> int:
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(what + " must be an integer")
    return v


def _date(v, what: str) -> date:
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(what + " invalid")
    return date.fromisoformat(v)


def _cents(d: Decimal) -> int:
    return int((d * 100).to_integral_value())


def _allocate(total_cents: int, basis: list[Fraction]) -> list[int]:
    n = len(basis)
    if total_cents == 0:
        return [0] * n
    B = sum(basis, Fraction(0))
    if B <= 0:
        raise ValueError("no basis to spread a charge")
    sign = 1 if total_cents > 0 else -1
    A = abs(total_cents)
    floors = []
    rems = []
    for b in basis:
        sh = Fraction(A) * b / B
        f = sh.numerator // sh.denominator
        floors.append(f)
        rems.append(sh - f)
    missing = A - sum(floors)
    order = sorted(range(n), key=lambda i: (-rems[i], i))
    for i in order[:missing]:
        floors[i] += 1
    return [sign * f for f in floors]


def _parse(text: str) -> GoodsReceipt:
    doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs)
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    items = []
    raw_items = doc.get("items")
    if not isinstance(raw_items, list) or not raw_items:
        raise ValueError("items required")
    for it in raw_items:
        if not isinstance(it, dict):
            raise ValueError("bad item")
        q = _int(it.get("quantity"), "quantity")
        price = _money(it.get("unit_price"), "unit_price") if False else None
        up = it.get("unit_price")
        if not isinstance(up, dict) or up.get("currency") != "EUR":
            raise ValueError("unit_price invalid")
        price = _dec(up.get("amount"), "unit_price")
        if price < 0:
            raise ValueError("negative unit price")
        w = _dec(it.get("weight_kg"), "weight_kg")
        if w < 0:
            raise ValueError("negative weight")
        items.append(ReceiptLine(_str(it.get("item"), "item"), q, price, w))
    raw_ch = doc.get("charges")
    if not isinstance(raw_ch, list):
        raise ValueError("charges required")
    charges = []
    for c in raw_ch:
        if not isinstance(c, dict):
            raise ValueError("bad charge")
        kind = c.get("kind")
        if kind not in KINDS:
            raise ValueError("unknown charge kind")
        ref = c.get("reference")
        if not isinstance(ref, str):
            raise ValueError("reference invalid")
        charges.append(Charge(kind, ref, _money(c.get("amount"), "charge amount")))
    free = _int(doc.get("free_days"), "free_days")
    if free < 0:
        raise ValueError("free_days negative")
    fee = _money(doc.get("storage_fee_per_day"), "storage fee")
    if fee < 0:
        raise ValueError("negative fee")
    return GoodsReceipt(
        _str(doc.get("receipt_number"), "receipt_number"),
        _date(doc.get("arrival_date"), "arrival_date"),
        _date(doc.get("pickup_date"), "pickup_date"),
        free, fee, items, charges)


def _amt(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def landed_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `GoodsReceipt`. Return one JSON document with the
    fields of `LandedCosts`. Raise ValueError to reject the receipt."""
    r = _parse(text)
    days = (r.pickup_date - r.arrival_date).days + 1
    if days < 1:
        raise ValueError("pickup before arrival")
    storage = Decimal(max(0, days - r.free_days)) * r.storage_fee_per_day

    goods = []
    for l in r.items:
        v = l.unit_price * l.quantity
        if v != v.quantize(CENT):
            raise ValueError("goods value not in whole cents")
        goods.append(v)

    totals = {k: 0 for k in KINDS}
    for c in r.charges:
        totals[c.kind] += _cents(c.amount)
    storage_c = _cents(storage)

    w_basis = [Fraction(l.weight_kg) for l in r.items]
    v_basis = [Fraction(g) for g in goods]
    q_basis = [Fraction(l.quantity) for l in r.items]

    n = len(r.items)
    shares = [0] * n
    plan = [
        (totals["freight"], w_basis),
        (storage_c, w_basis),
        (totals["insurance"], v_basis),
        (totals["customs_duty"], v_basis),
        (totals["handling"], q_basis),
    ]
    for tot, basis in plan:
        alloc = _allocate(tot, basis)
        for i in range(n):
            shares[i] += alloc[i]

    lines = []
    total_ch = Decimal(0)
    total_landed = Decimal(0)
    out_lines = []
    for i, l in enumerate(r.items):
        ch = Decimal(shares[i]).scaleb(-2)
        landed = goods[i] + ch
        unit = (landed / l.quantity).quantize(Decimal("0.0001"), rounding=ROUND_HALF_UP)
        total_ch += ch
        total_landed += landed
        out_lines.append({
            "item": l.item,
            "quantity": l.quantity,
            "goods_value": _amt(goods[i]),
            "charges": _amt(ch),
            "landed_cost": _amt(landed),
            "unit_cost": str(unit),
        })
    return json.dumps({
        "receipt_number": r.receipt_number,
        "storage": _amt(storage),
        "lines": out_lines,
        "total_charges": _amt(total_ch),
        "total_landed_cost": _amt(total_landed),
    })
