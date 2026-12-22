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


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _obj(v):
    if not isinstance(v, dict):
        raise ValueError("object expected")
    return v


def _str(v):
    if not isinstance(v, str):
        raise ValueError("string expected")
    return v


def _int(v):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError("integer expected")
    return v


def _dec(v):
    if not isinstance(v, str):
        raise ValueError("decimal string expected")
    try:
        d = Decimal(v.strip())
    except InvalidOperation:
        raise ValueError("bad decimal")
    if not d.is_finite():
        raise ValueError("bad decimal")
    return d


def _money(v):
    o = _obj(v)
    if o.get("currency") != "EUR":
        raise ValueError("currency must be EUR")
    return _dec(o.get("amount"))


def _date(v):
    s = _str(v)
    if len(s) != 10:
        raise ValueError("bad date")
    return date.fromisoformat(s)


def _fmt(d: Decimal) -> str:
    return str(d.quantize(CENT, rounding=ROUND_HALF_UP) + Decimal(0))


def _money_out(d: Decimal) -> dict:
    return {"amount": _fmt(d), "currency": "EUR"}


def _spread(total_cents: int, weights: list) -> list:
    """Spread total_cents (int, may be negative) by weights; returns list of int cents."""
    n = len(weights)
    if total_cents == 0:
        return [0] * n
    W = sum(weights, Fraction(0))
    if W == 0:
        raise ValueError("no basis to spread charge")
    sign = 1 if total_cents > 0 else -1
    c = abs(total_cents)
    floors = []
    rems = []
    for w in weights:
        share = Fraction(c) * w / W
        f = share.numerator // share.denominator
        floors.append(f)
        rems.append(share - f)
    missing = c - sum(floors)
    order = sorted(range(n), key=lambda i: (-rems[i], i))
    for i in order[:missing]:
        floors[i] += 1
    return [sign * f for f in floors]


def _parse(text: str) -> GoodsReceipt:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dupes)
    except (json.JSONDecodeError, RecursionError):
        raise ValueError("invalid JSON")
    doc = _obj(doc)
    free_days = _int(doc.get("free_days"))
    if free_days < 0:
        raise ValueError("free_days negative")
    fee = _money(doc.get("storage_fee_per_day"))
    if fee < 0:
        raise ValueError("negative fee")
    raw_items = doc.get("items")
    if not isinstance(raw_items, list) or not raw_items:
        raise ValueError("items required")
    items = []
    for r in raw_items:
        r = _obj(r)
        price = _money(r.get("unit_price"))
        weight = _dec(r.get("weight_kg"))
        if price < 0 or weight < 0:
            raise ValueError("negative price or weight")
        items.append(ReceiptLine(_str(r.get("item")), _int(r.get("quantity")), price, weight))
    raw_ch = doc.get("charges")
    if not isinstance(raw_ch, list):
        raise ValueError("charges must be a list")
    charges = []
    for r in raw_ch:
        r = _obj(r)
        amt = _money(r.get("amount"))
        if amt != amt.quantize(CENT):
            raise ValueError("charge amount has fractions of cents")
        ref = r.get("reference")
        charges.append(Charge(_str(r.get("kind")), ref if isinstance(ref, str) else "", amt))
    return GoodsReceipt(
        _str(doc.get("receipt_number")),
        _date(doc.get("arrival_date")),
        _date(doc.get("pickup_date")),
        free_days, fee, items, charges,
    )


def landed_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `GoodsReceipt`. Return one JSON document with the
    fields of `LandedCosts`. Raise ValueError to reject the receipt."""
    try:
        return _compute(text)
    except (InvalidOperation, TypeError, KeyError, ArithmeticError) as e:
        raise ValueError(str(e))


def _compute(text: str) -> str:
    r = _parse(text)

    totals = {"freight": Decimal(0), "insurance": Decimal(0),
              "customs_duty": Decimal(0), "handling": Decimal(0)}
    for c in r.charges:
        if c.kind not in totals:
            raise ValueError("unknown charge kind")
        totals[c.kind] += c.amount

    if r.pickup_date < r.arrival_date:
        raise ValueError("pickup before arrival")
    days = (r.pickup_date - r.arrival_date).days + 1
    charged = max(0, days - r.free_days)
    storage = (r.storage_fee_per_day * charged).quantize(CENT, rounding=ROUND_HALF_UP)

    goods = [(it.unit_price * it.quantity).quantize(CENT, rounding=ROUND_HALF_UP) for it in r.items]
    w_weight = [Fraction(it.weight_kg) for it in r.items]
    w_value = [Fraction(g) for g in goods]
    w_qty = [Fraction(it.quantity) for it in r.items]

    def cents(d: Decimal) -> int:
        return int((d * 100).to_integral_value())

    plan = [
        (totals["freight"], w_weight),
        (storage, w_weight),
        (totals["insurance"], w_value),
        (totals["customs_duty"], w_value),
        (totals["handling"], w_qty),
    ]
    n = len(r.items)
    line_cents = [0] * n
    for total, w in plan:
        shares = _spread(cents(total), w)
        for i in range(n):
            line_cents[i] += shares[i]

    lines = []
    tot_ch = Decimal(0)
    tot_landed = Decimal(0)
    for i, it in enumerate(r.items):
        ch = Decimal(line_cents[i]).scaleb(-2)
        landed = goods[i] + ch
        unit = (landed / it.quantity).quantize(Decimal("0.0001"), rounding=ROUND_HALF_UP)
        lines.append(LandedLine(it.item, it.quantity, goods[i], ch, landed, unit))
        tot_ch += ch
        tot_landed += landed

    res = LandedCosts(r.receipt_number, storage, lines, tot_ch, tot_landed)
    out = {
        "receipt_number": res.receipt_number,
        "storage": _money_out(res.storage),
        "lines": [
            {
                "item": l.item,
                "quantity": l.quantity,
                "goods_value": _money_out(l.goods_value),
                "charges": _money_out(l.charges),
                "landed_cost": _money_out(l.landed_cost),
                "unit_cost": str(l.unit_cost.quantize(Decimal("0.0001")) + Decimal(0)),
            }
            for l in res.lines
        ],
        "total_charges": _money_out(res.total_charges),
        "total_landed_cost": _money_out(res.total_landed_cost),
    }
    return json.dumps(out)
