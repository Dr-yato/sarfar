import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation


@dataclass
class Money:
    amount: Decimal
    currency: str            # ISO 4217 code


@dataclass
class OpeningBalance:
    account: str
    balance: Money


@dataclass
class EntryLine:
    account: str
    side: str
    amount: Money


@dataclass
class JournalEntry:
    entry_number: str
    posting_date: date
    status: str
    lines: list[EntryLine]


@dataclass
class TrialBalanceRequest:
    period_start: date
    period_end: date
    opening_balances: list[OpeningBalance]
    entries: list[JournalEntry]


@dataclass
class TrialBalanceRow:
    account: str
    currency: str
    opening: Money
    debit: Money
    credit: Money
    closing: Money


@dataclass
class CurrencyTotal:
    currency: str
    debit: Money
    credit: Money


@dataclass
class TrialBalance:
    rows: list[TrialBalanceRow]
    totals: list[CurrencyTotal]
    posted_entries: int


_MINOR = {"JPY": 0, "KRW": 0, "VND": 0, "CLP": 0, "ISK": 0, "UGX": 0, "PYG": 0,
          "KWD": 3, "BHD": 3, "OMR": 3, "JOD": 3, "TND": 3}


def _places(cur: str) -> int:
    return _MINOR.get(cur, 2)


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _str(v) -> str:
    if not isinstance(v, str):
        raise ValueError("expected string")
    return v


def _date(v) -> date:
    s = _str(v)
    if len(s) != 10:
        raise ValueError("bad date")
    return date.fromisoformat(s)


def _money(v) -> Money:
    if not isinstance(v, dict):
        raise ValueError("bad money")
    cur = _str(v["currency"])
    if len(cur) != 3 or not cur.isalpha() or not cur.isupper() or not cur.isascii():
        raise ValueError("bad currency")
    try:
        amt = Decimal(_str(v["amount"]).strip())
    except InvalidOperation:
        raise ValueError("bad amount")
    if not amt.is_finite():
        raise ValueError("bad amount")
    if amt.as_tuple().exponent < -_places(cur):
        raise ValueError("too many decimals")
    return Money(amt, cur)


def _parse(text: str) -> TrialBalanceRequest:
    doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs)
    if not isinstance(doc, dict):
        raise ValueError("bad document")
    ps = _date(doc["period_start"])
    pe = _date(doc["period_end"])
    obs = []
    if not isinstance(doc["opening_balances"], list):
        raise ValueError("bad openings")
    for o in doc["opening_balances"]:
        obs.append(OpeningBalance(_str(o["account"]), _money(o["balance"])))
    if not isinstance(doc["entries"], list):
        raise ValueError("bad entries")
    entries = []
    for e in doc["entries"]:
        if not isinstance(e, dict):
            raise ValueError("bad entry")
        status = _str(e["status"])
        pd = _date(e["posting_date"])
        num = _str(e["entry_number"])
        lines = []
        raw = e["lines"]
        if not isinstance(raw, list):
            raise ValueError("bad lines")
        if status == "posted" and ps <= pd <= pe:
            for l in raw:
                lines.append(EntryLine(_str(l["account"]), _str(l["side"]), _money(l["amount"])))
        entries.append(JournalEntry(num, pd, status, lines))
    return TrialBalanceRequest(ps, pe, obs, entries)


def _fmt(d: Decimal, cur: str) -> dict:
    q = Decimal(1).scaleb(-_places(cur))
    return {"amount": format((d + 0).quantize(q), "f"), "currency": cur}


def _acct_key(a: str):
    return (0, int(a), a) if a.isascii() and a.isdigit() else (1, 0, a)


def _compute(text: str) -> str:
    req = _parse(text)
    if req.period_start > req.period_end:
        raise ValueError("bad period")

    opening: dict = {}
    for o in req.opening_balances:
        k = (o.account, o.balance.currency)
        opening[k] = opening.get(k, Decimal(0)) + o.balance.amount

    debit: dict = {}
    credit: dict = {}
    touched = set()
    count = 0
    seen = set()
    for e in req.entries:
        if e.status not in ("posted", "parked"):
            raise ValueError("bad status")
        if e.status != "posted" or not (req.period_start <= e.posting_date <= req.period_end):
            continue
        if e.entry_number in seen:
            raise ValueError("duplicate entry")
        seen.add(e.entry_number)
        if not e.lines:
            raise ValueError("empty entry")
        curs = {l.amount.currency for l in e.lines}
        if len(curs) != 1:
            raise ValueError("mixed currency")
        d = Decimal(0)
        c = Decimal(0)
        for l in e.lines:
            if l.side == "D":
                d += l.amount.amount
            elif l.side == "C":
                c += l.amount.amount
            else:
                raise ValueError("bad side")
        if d != c:
            raise ValueError("unbalanced entry")
        for l in e.lines:
            k = (l.account, l.amount.currency)
            touched.add(k)
            tgt = debit if l.side == "D" else credit
            tgt[k] = tgt.get(k, Decimal(0)) + l.amount.amount
        count += 1

    keys = set(touched)
    for k, v in opening.items():
        if v != 0:
            keys.add(k)
    ordered = sorted(keys, key=lambda k: (_acct_key(k[0]), k[1]))

    rows = []
    tot_d: dict = {}
    tot_c: dict = {}
    for k in ordered:
        acct, cur = k
        o = opening.get(k, Decimal(0))
        d = debit.get(k, Decimal(0))
        c = credit.get(k, Decimal(0))
        rows.append({
            "account": acct,
            "currency": cur,
            "opening": _fmt(o, cur),
            "debit": _fmt(d, cur),
            "credit": _fmt(c, cur),
            "closing": _fmt(o + d - c, cur),
        })
        tot_d[cur] = tot_d.get(cur, Decimal(0)) + d
        tot_c[cur] = tot_c.get(cur, Decimal(0)) + c

    totals = []
    for cur in sorted(tot_d):
        if tot_d[cur] != tot_c[cur]:
            raise ValueError("totals disagree")
        totals.append({"currency": cur, "debit": _fmt(tot_d[cur], cur),
                       "credit": _fmt(tot_c[cur], cur)})

    return json.dumps({"rows": rows, "totals": totals, "posted_entries": count})


def trial_balance(text: str) -> str:
    """`text` is one JSON document with the fields of `TrialBalanceRequest`. Return one JSON document with the
    fields of `TrialBalance`. Raise ValueError to reject the trial balance."""
    try:
        return _compute(text)
    except ValueError:
        raise
    except (KeyError, TypeError, AttributeError, InvalidOperation, OverflowError) as ex:
        raise ValueError(f"invalid document: {ex!r}")
