import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


@dataclass
class Participant:
    company: str             # company code
    name: str


@dataclass
class IcItem:
    item_number: str
    creditor: str            # company code of the company that issued the item
    debtor: str              # company code of the company that owes it
    due_date: date
    amount: Decimal          # EUR; negative for a credit note
    paid: Decimal            # EUR, already paid outside the netting
    disputed: bool


@dataclass
class NettingRequest:        # the document that comes in
    settlement_date: date
    netting_centre: str      # company code of the netting centre
    participants: list[Participant]
    items: list[IcItem]


@dataclass
class Position:
    company: str
    receivables: Decimal     # EUR
    payables: Decimal        # EUR
    net: Decimal             # EUR; receivables less payables, positive when the company receives


@dataclass
class Settlement:
    payer: str               # company code
    payee: str               # company code
    amount: Decimal          # EUR


@dataclass
class NettingResult:         # the document to return
    positions: list[Position]      # in order of company code
    settlements: list[Settlement]  # in order of company code
    netted_items: int
    paid_in: Decimal         # EUR, paid to the netting centre
    paid_out: Decimal        # EUR, paid by the netting centre


_CENT = Decimal("0.01")


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError(f"duplicate key {k}")
        d[k] = v
    return d


def _str(v, what):
    if not isinstance(v, str) or not v:
        raise ValueError(f"{what} must be a non-empty string")
    return v


def _obj(v, what):
    if not isinstance(v, dict):
        raise ValueError(f"{what} must be an object")
    return v


def _date(v, what):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(f"{what} must be a date")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(f"{what} is not a valid date")


def _money(v, what):
    o = _obj(v, what)
    if o.get("currency") != "EUR":
        raise ValueError(f"{what} must be in EUR")
    a = o.get("amount")
    if not isinstance(a, str):
        raise ValueError(f"{what} amount must be a string")
    try:
        d = Decimal(a.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(f"{what} amount is not a number")
    if not d.is_finite():
        raise ValueError(f"{what} amount is not finite")
    if d != d.quantize(_CENT):
        raise ValueError(f"{what} amount has too many decimals")
    return d


def _out(d: Decimal) -> dict:
    return {"amount": str(d.quantize(_CENT, rounding=ROUND_HALF_UP)), "currency": "EUR"}


def _parse(text: str) -> NettingRequest:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dupes)
    except json.JSONDecodeError as e:
        raise ValueError(str(e))
    doc = _obj(doc, "document")
    sd = _date(doc.get("settlement_date"), "settlement_date")
    centre = _str(doc.get("netting_centre"), "netting_centre")
    parts_raw = doc.get("participants")
    items_raw = doc.get("items")
    if not isinstance(parts_raw, list) or not isinstance(items_raw, list):
        raise ValueError("participants and items must be lists")
    parts = []
    for p in parts_raw:
        p = _obj(p, "participant")
        name = p.get("name", "")
        if not isinstance(name, str):
            raise ValueError("name must be a string")
        parts.append(Participant(_str(p.get("company"), "company"), name))
    items = []
    for it in items_raw:
        it = _obj(it, "item")
        disputed = it.get("disputed")
        if not isinstance(disputed, bool):
            raise ValueError("disputed must be a boolean")
        items.append(IcItem(
            _str(it.get("item_number"), "item_number"),
            _str(it.get("creditor"), "creditor"),
            _str(it.get("debtor"), "debtor"),
            _date(it.get("due_date"), "due_date"),
            _money(it.get("amount"), "amount"),
            _money(it.get("paid"), "paid"),
            disputed,
        ))
    return NettingRequest(sd, centre, parts, items)


def net_intercompany(text: str) -> str:
    """`text` is one JSON document with the fields of `NettingRequest`. Return one JSON document with the
    fields of `NettingResult`."""
    req = _parse(text)
    codes = [p.company for p in req.participants]
    if len(set(codes)) != len(codes):
        raise ValueError("duplicate participant")
    if req.netting_centre not in codes:
        raise ValueError("netting centre is not a participant")
    numbers = [i.item_number for i in req.items]
    if len(set(numbers)) != len(numbers):
        raise ValueError("duplicate item number")

    members = set(codes)
    rec = {c: Decimal(0) for c in codes}
    pay = {c: Decimal(0) for c in codes}
    count = 0
    for it in req.items:
        if it.disputed or it.due_date > req.settlement_date:
            continue
        if it.creditor not in members or it.debtor not in members:
            continue
        open_amt = it.amount - it.paid
        if open_amt == 0:
            continue
        rec[it.creditor] += open_amt
        pay[it.debtor] += open_amt
        count += 1

    positions = []
    settlements = []
    paid_in = Decimal(0)
    paid_out = Decimal(0)
    for c in sorted(codes):
        net = rec[c] - pay[c]
        positions.append(Position(c, rec[c], pay[c], net))
        if c == req.netting_centre or net == 0:
            continue
        if net > 0:
            settlements.append(Settlement(req.netting_centre, c, net))
            paid_out += net
        else:
            settlements.append(Settlement(c, req.netting_centre, -net))
            paid_in += -net

    result = NettingResult(positions, settlements, count, paid_in, paid_out)
    return json.dumps({
        "positions": [
            {
                "company": p.company,
                "receivables": _out(p.receivables),
                "payables": _out(p.payables),
                "net": _out(p.net),
            }
            for p in result.positions
        ],
        "settlements": [
            {"payer": s.payer, "payee": s.payee, "amount": _out(s.amount)}
            for s in result.settlements
        ],
        "netted_items": result.netted_items,
        "paid_in": _out(result.paid_in),
        "paid_out": _out(result.paid_out),
    })
