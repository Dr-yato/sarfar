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


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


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
    except (InvalidOperation, ValueError):
        raise ValueError("bad decimal")
    if not d.is_finite():
        raise ValueError("bad decimal")
    return d


def _money(v):
    if not isinstance(v, dict):
        raise ValueError("amount expected")
    if v.get("currency") != "EUR":
        raise ValueError("currency must be EUR")
    d = _dec(v.get("amount"))
    if d != d.quantize(CENT):
        raise ValueError("too many decimal places")
    return d.quantize(CENT)


def _date(v):
    s = _str(v)
    if len(s) != 10:
        raise ValueError("bad date")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError("bad date")


def _parse(text: str) -> GoodsReceipt:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs)
    except (json.JSONDecodeError, TypeError, RecursionError):
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("object expected")
    items_raw = doc.get("items")
    charges_raw = doc.get("charges")
    if not isinstance(items_raw, list) or not isinstance(charges_raw, list):
        raise ValueError("lists expected")
    items = []
    for it in items_raw:
        if not isinstance(it, dict):
            raise ValueError("bad item")
        w = _dec(it.get("weight_kg"))
        if w < 0:
            raise ValueError("negative weight")
        price = _money(it.get("unit_price"))
        if price < 0:
            raise ValueError("negative price")
        items.append(ReceiptLine(_str(it.get("item")), _int(it.get("quantity")), price, w))
    charges = []
    for c in charges_raw:
        if not isinstance(c, dict):
            raise ValueError("bad charge")
        charges.append(Charge(_str(c.get("kind")), _str(c.get("reference")), _money(c.get("amount"))))
    free = _int(doc.get("free_days"))
    if free < 0:
        raise ValueError("negative free days")
    fee = _money(doc.get("storage_fee_per_day"))
    if fee < 0:
        raise ValueError("negative fee")
    return GoodsReceipt(_str(doc.get("receipt_number")), _date(doc.get("arrival_date")),
                        _date(doc.get("pickup_date")), free, fee, items, charges)


def _spread(total: Decimal, bases: list) -> list[int]:
    """Return shares in cents summing exactly to total."""
    total_c = int(total * 100)
    n = len(bases)
    if total_c == 0:
        return [0] * n
    s = sum(bases, Fraction(0))
    if s <= 0:
        raise ValueError("cannot spread charge: zero basis")
    cuts = []
    rems = []
    for b in bases:
        exact = Fraction(total_c) * b / s
        t = int(exact)  # toward zero
        cuts.append(t)
        rems.append(abs(exact - t))
    left = total_c - sum(cuts)
    sign = 1 if left > 0 else -1
    order = sorted(range(n), key=lambda i: (-rems[i], i))
    for i in order[:abs(left)]:
        cuts[i] += sign
    return cuts


def landed_costs(text: str) -> str:
    r = _parse(text)
    if not r.items:
        raise ValueError("no items")
    days = (r.pickup_date - r.arrival_date).days
    if days < 0:
        raise ValueError("pickup before arrival")
    days += 1
    storage = (r.storage_fee_per_day * max(0, days - r.free_days)).quantize(CENT)

    totals = {"freight": Decimal(0), "insurance": Decimal(0),
              "customs_duty": Decimal(0), "handling": Decimal(0)}
    for c in r.charges:
        if c.kind not in totals:
            raise ValueError("unknown charge kind")
        totals[c.kind] += c.amount

    weights = [Fraction(i.weight_kg) for i in r.items]
    values_d = [(i.unit_price * i.quantity).quantize(CENT) for i in r.items]
    values = [Fraction(v) for v in values_d]
    qtys = [Fraction(i.quantity) for i in r.items]

    n = len(r.items)
    line_charges = [0] * n
    for total, bases in ((totals["freight"], weights), (storage, weights),
                         (totals["insurance"], values), (totals["customs_duty"], values),
                         (totals["handling"], qtys)):
        sh = _spread(total, bases)
        for i in range(n):
            line_charges[i] += sh[i]

    lines = []
    tc = Decimal(0)
    tl = Decimal(0)
    for i, it in enumerate(r.items):
        ch = Decimal(line_charges[i]).scaleb(-2).quantize(CENT)
        landed = values_d[i] + ch
        unit = (landed / it.quantity).quantize(Decimal("0.0001"), rounding=ROUND_HALF_UP)
        lines.append(LandedLine(it.item, it.quantity, values_d[i], ch, landed, unit))
        tc += ch
        tl += landed

    def m(d):
        return {"amount": str(d.quantize(CENT)), "currency": "EUR"}

    out = {
        "receipt_number": r.receipt_number,
        "storage": m(storage),
        "lines": [{
            "item": l.item,
            "quantity": l.quantity,
            "goods_value": m(l.goods_value),
            "charges": m(l.charges),
            "landed_cost": m(l.landed_cost),
            "unit_cost": str(l.unit_cost),
        } for l in lines],
        "total_charges": m(tc),
        "total_landed_cost": m(tl),
    }
    return json.dumps(out)
