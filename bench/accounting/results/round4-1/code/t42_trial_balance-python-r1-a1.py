import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation

# How the JSON documents write values:
#   an amount of money (`Money` below) is an object {"amount": "12.50", "currency": "USD"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


@dataclass
class Money:
    amount: Decimal
    currency: str            # ISO 4217 code


@dataclass
class OpeningBalance:
    account: str
    balance: Money           # signed: a debit balance is positive, a credit balance negative


@dataclass
class EntryLine:
    account: str
    side: str                # "D" for debit, "C" for credit
    amount: Money            # negative for a red storno


@dataclass
class JournalEntry:
    entry_number: str
    posting_date: date
    status: str              # "posted" or "parked"
    lines: list[EntryLine]


@dataclass
class TrialBalanceRequest:   # the document that comes in
    period_start: date
    period_end: date
    opening_balances: list[OpeningBalance]
    entries: list[JournalEntry]


@dataclass
class TrialBalanceRow:
    account: str
    currency: str
    opening: Money           # signed, as `OpeningBalance.balance`
    debit: Money
    credit: Money
    closing: Money           # signed


@dataclass
class CurrencyTotal:
    currency: str
    debit: Money
    credit: Money


@dataclass
class TrialBalance:          # the document to return
    rows: list[TrialBalanceRow]
    totals: list[CurrencyTotal]
    posted_entries: int


_MINOR = {
    "JPY": 0, "KRW": 0, "VND": 0, "CLP": 0, "ISK": 0, "UGX": 0, "PYG": 0, "XOF": 0, "XAF": 0,
    "KWD": 3, "BHD": 3, "OMR": 3, "JOD": 3, "TND": 3, "LYD": 3, "IQD": 3,
}


def _places(cur: str) -> int:
    return _MINOR.get(cur, 2)


def _pairs(pairs):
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


def _lst(v):
    if not isinstance(v, list):
        raise ValueError("array expected")
    return v


def _str(v):
    if not isinstance(v, str) or not v:
        raise ValueError("string expected")
    return v


def _date(v) -> date:
    s = _str(v)
    if len(s) != 10:
        raise ValueError("bad date")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError("bad date")


def _money(v) -> Money:
    o = _obj(v)
    a = o.get("amount")
    c = o.get("currency")
    if not isinstance(a, str):
        raise ValueError("amount must be a string")
    if not isinstance(c, str) or len(c) != 3 or not c.isascii() or not c.isalpha() or not c.isupper():
        raise ValueError("bad currency")
    try:
        d = Decimal(a.strip())
    except InvalidOperation:
        raise ValueError("bad amount")
    if not d.is_finite():
        raise ValueError("bad amount")
    exp = d.as_tuple().exponent
    if exp < -_places(c) and d != d.quantize(Decimal(1).scaleb(-_places(c))):
        raise ValueError("too many decimal places")
    return Money(d, c)


def _fmt(d: Decimal, cur: str) -> str:
    return str(d.quantize(Decimal(1).scaleb(-_places(cur))))


def _money_out(d: Decimal, cur: str) -> dict:
    return {"amount": _fmt(d, cur), "currency": cur}


def _acct_key(a: str):
    if a.isascii() and a.isdigit():
        return (0, int(a), a)
    return (1, 0, a)


def _parse(text: str) -> TrialBalanceRequest:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs)
    except (json.JSONDecodeError, RecursionError):
        raise ValueError("invalid JSON")
    doc = _obj(doc)
    ps = _date(doc.get("period_start"))
    pe = _date(doc.get("period_end"))
    if ps > pe:
        raise ValueError("period reversed")
    obs = []
    for o in _lst(doc.get("opening_balances")):
        o = _obj(o)
        obs.append(OpeningBalance(_str(o.get("account")), _money(o.get("balance"))))
    entries = []
    for e in _lst(doc.get("entries")):
        e = _obj(e)
        status = _str(e.get("status"))
        if status not in ("posted", "parked"):
            raise ValueError("bad status")
        lines = []
        for l in _lst(e.get("lines")):
            l = _obj(l)
            side = l.get("side")
            if side not in ("D", "C"):
                raise ValueError("bad side")
            lines.append(EntryLine(_str(l.get("account")), side, _money(l.get("amount"))))
        entries.append(JournalEntry(_str(e.get("entry_number")), _date(e.get("posting_date")), status, lines))
    return TrialBalanceRequest(ps, pe, obs, entries)


def trial_balance(text: str) -> str:
    """`text` is one JSON document with the fields of `TrialBalanceRequest`. Return one JSON document with the
    fields of `TrialBalance`. Raise ValueError to reject the trial balance."""
    req = _parse(text)

    opening: dict[tuple[str, str], Decimal] = {}
    for ob in req.opening_balances:
        k = (ob.account, ob.balance.currency)
        opening[k] = opening.get(k, Decimal(0)) + ob.balance.amount

    debits: dict[tuple[str, str], Decimal] = {}
    credits: dict[tuple[str, str], Decimal] = {}
    posted = 0
    for e in req.entries:
        if e.status != "posted":
            continue
        if not (req.period_start <= e.posting_date <= req.period_end):
            continue
        if not e.lines:
            raise ValueError("entry without lines")
        currencies = {l.amount.currency for l in e.lines}
        if len(currencies) != 1:
            raise ValueError("entry in several currencies")
        d_sum = sum((l.amount.amount for l in e.lines if l.side == "D"), Decimal(0))
        c_sum = sum((l.amount.amount for l in e.lines if l.side == "C"), Decimal(0))
        if d_sum != c_sum:
            raise ValueError("entry does not balance")
        posted += 1
        for l in e.lines:
            k = (l.account, l.amount.currency)
            target = debits if l.side == "D" else credits
            target[k] = target.get(k, Decimal(0)) + l.amount.amount
            # mark presence in both maps
            other = credits if l.side == "D" else debits
            other.setdefault(k, Decimal(0))

    keys = set()
    for k, v in opening.items():
        if v != 0 or k in debits:
            keys.add(k)
    keys.update(debits.keys())

    ordered = sorted(keys, key=lambda k: (_acct_key(k[0]), k[1]))
    rows = []
    tot_d: dict[str, Decimal] = {}
    tot_c: dict[str, Decimal] = {}
    for acct, cur in ordered:
        o = opening.get((acct, cur), Decimal(0))
        d = debits.get((acct, cur), Decimal(0))
        c = credits.get((acct, cur), Decimal(0))
        rows.append(TrialBalanceRow(acct, cur, Money(o, cur), Money(d, cur), Money(c, cur), Money(o + d - c, cur)))
        tot_d[cur] = tot_d.get(cur, Decimal(0)) + d
        tot_c[cur] = tot_c.get(cur, Decimal(0)) + c

    totals = []
    for cur in sorted(tot_d):
        if tot_d[cur] != tot_c[cur]:
            raise ValueError("totals do not agree")
        totals.append(CurrencyTotal(cur, Money(tot_d[cur], cur), Money(tot_c[cur], cur)))

    result = TrialBalance(rows, totals, posted)
    out = {
        "rows": [
            {
                "account": r.account,
                "currency": r.currency,
                "opening": _money_out(r.opening.amount, r.currency),
                "debit": _money_out(r.debit.amount, r.currency),
                "credit": _money_out(r.credit.amount, r.currency),
                "closing": _money_out(r.closing.amount, r.currency),
            }
            for r in result.rows
        ],
        "totals": [
            {
                "currency": t.currency,
                "debit": _money_out(t.debit.amount, t.currency),
                "credit": _money_out(t.credit.amount, t.currency),
            }
            for t in result.totals
        ],
        "posted_entries": result.posted_entries,
    }
    return json.dumps(out)
