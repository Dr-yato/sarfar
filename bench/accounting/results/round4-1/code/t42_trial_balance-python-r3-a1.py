import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, localcontext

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


_EXPONENTS = {
    "JPY": 0, "KRW": 0, "VND": 0, "CLP": 0, "ISK": 0, "UGX": 0, "PYG": 0,
    "KWD": 3, "BHD": 3, "OMR": 3, "JOD": 3, "TND": 3, "LYD": 3, "IQD": 3,
}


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


def _list(v):
    if not isinstance(v, list):
        raise ValueError("array expected")
    return v


def _str(v):
    if not isinstance(v, str) or not v:
        raise ValueError("string expected")
    return v


def _date(v):
    s = _str(v)
    if len(s) != 10:
        raise ValueError("bad date")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError("bad date")


def _quant(cur):
    return Decimal(1).scaleb(-_EXPONENTS.get(cur, 2))


def _money(v) -> Money:
    o = _obj(v)
    cur = _str(o.get("currency"))
    if len(cur) != 3 or not cur.isascii() or not cur.isalpha() or not cur.isupper():
        raise ValueError("bad currency")
    a = o.get("amount")
    if not isinstance(a, str):
        raise ValueError("amount must be a string")
    try:
        d = Decimal(a.strip())
    except (InvalidOperation, ValueError):
        raise ValueError("bad amount")
    if not d.is_finite():
        raise ValueError("bad amount")
    q = _quant(cur)
    if d != d.quantize(q):
        raise ValueError("amount has too many places")
    return Money(d, cur)


def _fmt(d: Decimal, cur: str) -> dict:
    return {"amount": str(d.quantize(_quant(cur))), "currency": cur}


def trial_balance(text: str) -> str:
    with localcontext() as ctx:
        ctx.prec = 60
        try:
            doc = _obj(json.loads(text, object_pairs_hook=_no_dupes))
        except (TypeError, RecursionError):
            raise ValueError("bad document")
        return _run(doc)


def _run(doc) -> str:
    start = _date(doc.get("period_start"))
    end = _date(doc.get("period_end"))
    if start > end:
        raise ValueError("bad period")

    opening: dict[tuple[str, str], Decimal] = {}
    for ob in _list(doc.get("opening_balances")):
        o = _obj(ob)
        acc = _str(o.get("account"))
        m = _money(o.get("balance"))
        key = (acc, m.currency)
        if key in opening:
            raise ValueError("duplicate opening balance")
        opening[key] = m.amount

    debits: dict[tuple[str, str], Decimal] = {}
    credits: dict[tuple[str, str], Decimal] = {}
    touched: set[tuple[str, str]] = set()
    seen_numbers: set[str] = set()
    count = 0

    for e in _list(doc.get("entries")):
        eo = _obj(e)
        num = _str(eo.get("entry_number"))
        pdate = _date(eo.get("posting_date"))
        status = _str(eo.get("status"))
        if status not in ("posted", "parked"):
            raise ValueError("bad status")
        lines = _list(eo.get("lines"))
        if status != "posted" or pdate < start or pdate > end:
            continue
        if num in seen_numbers:
            raise ValueError("duplicate entry number")
        seen_numbers.add(num)
        if not lines:
            raise ValueError("entry without lines")
        cur = None
        dsum = Decimal(0)
        csum = Decimal(0)
        parsed = []
        for ln in lines:
            lo = _obj(ln)
            acc = _str(lo.get("account"))
            side = lo.get("side")
            if side not in ("D", "C"):
                raise ValueError("bad side")
            m = _money(lo.get("amount"))
            if cur is None:
                cur = m.currency
            elif cur != m.currency:
                raise ValueError("mixed currencies in entry")
            if side == "D":
                dsum += m.amount
            else:
                csum += m.amount
            parsed.append((acc, side, m.amount))
        if dsum != csum:
            raise ValueError("entry does not balance")
        for acc, side, amt in parsed:
            key = (acc, cur)
            touched.add(key)
            target = debits if side == "D" else credits
            target[key] = target.get(key, Decimal(0)) + amt
        count += 1

    keys = set(touched)
    for k, v in opening.items():
        if v != 0:
            keys.add(k)

    rows = []
    tot_d: dict[str, Decimal] = {}
    tot_c: dict[str, Decimal] = {}
    for acc, cur in sorted(keys):
        op = opening.get((acc, cur), Decimal(0))
        d = debits.get((acc, cur), Decimal(0))
        c = credits.get((acc, cur), Decimal(0))
        cl = op + d - c
        rows.append({
            "account": acc,
            "currency": cur,
            "opening": _fmt(op, cur),
            "debit": _fmt(d, cur),
            "credit": _fmt(c, cur),
            "closing": _fmt(cl, cur),
        })
        tot_d[cur] = tot_d.get(cur, Decimal(0)) + d
        tot_c[cur] = tot_c.get(cur, Decimal(0)) + c

    totals = []
    for cur in sorted(tot_d):
        if tot_d[cur] != tot_c[cur]:
            raise ValueError("totals do not agree")
        totals.append({
            "currency": cur,
            "debit": _fmt(tot_d[cur], cur),
            "credit": _fmt(tot_c[cur], cur),
        })

    return json.dumps({"rows": rows, "totals": totals, "posted_entries": count})
