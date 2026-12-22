import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, localcontext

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


_ZERO_DEC = {
    "JPY", "KRW", "VND", "CLP", "ISK", "UGX", "PYG", "RWF", "XAF", "XOF",
    "XPF", "KMF", "GNF", "DJF", "BIF", "VUV",
}
_THREE_DEC = {"KWD", "BHD", "OMR", "JOD", "TND", "LYD", "IQD"}
_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
_CUR_RE = re.compile(r"^[A-Z]{3}$")


def _places(cur: str) -> int:
    if cur in _ZERO_DEC:
        return 0
    if cur in _THREE_DEC:
        return 3
    return 2


def _quantum(cur: str) -> Decimal:
    return Decimal(1).scaleb(-_places(cur))


def _obj(v, what):
    if not isinstance(v, dict):
        raise ValueError(f"{what} must be an object")
    return v


def _list(v, what):
    if not isinstance(v, list):
        raise ValueError(f"{what} must be an array")
    return v


def _str(v, what):
    if not isinstance(v, str) or not v:
        raise ValueError(f"{what} must be a non-empty string")
    return v


def _date(v, what):
    s = _str(v, what)
    if not _DATE_RE.match(s):
        raise ValueError(f"bad date in {what}")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError(f"bad date in {what}")


def _money(v, what) -> Money:
    o = _obj(v, what)
    a = o.get("amount")
    c = o.get("currency")
    if not isinstance(a, str):
        raise ValueError(f"{what} amount must be a string")
    if not isinstance(c, str) or not _CUR_RE.match(c):
        raise ValueError(f"{what} currency invalid")
    try:
        d = Decimal(a.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(f"{what} amount invalid")
    if not d.is_finite():
        raise ValueError(f"{what} amount invalid")
    try:
        with localcontext() as ctx:
            ctx.prec = 60
            q = d.quantize(_quantum(c))
    except InvalidOperation:
        raise ValueError(f"{what} amount invalid")
    if q != d:
        raise ValueError(f"{what} amount has too many decimals for {c}")
    return Money(q, c)


def _no_dups(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _parse(text: str) -> TrialBalanceRequest:
    if not isinstance(text, str):
        raise ValueError("input must be text")
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except (ValueError, RecursionError):
        raise ValueError("invalid JSON")
    doc = _obj(doc, "document")
    ps = _date(doc.get("period_start"), "period_start")
    pe = _date(doc.get("period_end"), "period_end")
    if ps > pe:
        raise ValueError("period start after end")
    obs = []
    for i, o in enumerate(_list(doc.get("opening_balances"), "opening_balances")):
        o = _obj(o, "opening balance")
        obs.append(OpeningBalance(_str(o.get("account"), "account"),
                                  _money(o.get("balance"), "opening balance")))
    entries = []
    for e in _list(doc.get("entries"), "entries"):
        e = _obj(e, "entry")
        num = _str(e.get("entry_number"), "entry_number")
        pd = _date(e.get("posting_date"), "posting_date")
        st = e.get("status")
        if st not in ("posted", "parked"):
            raise ValueError("bad status")
        lines = []
        for ln in _list(e.get("lines"), "lines"):
            ln = _obj(ln, "line")
            side = ln.get("side")
            if side not in ("D", "C"):
                raise ValueError("bad side")
            lines.append(EntryLine(_str(ln.get("account"), "account"), side,
                                   _money(ln.get("amount"), "line amount")))
        entries.append(JournalEntry(num, pd, st, lines))
    return TrialBalanceRequest(ps, pe, obs, entries)


def _fmt(d: Decimal, cur: str) -> dict:
    d = (d + Decimal(0)).quantize(_quantum(cur))
    if d == 0:
        d = abs(d)
    return {"amount": str(d), "currency": cur}


def _acct_key(a: str):
    if a.isascii() and a.isdigit():
        return (0, int(a), a)
    return (1, 0, a)


def trial_balance(text: str) -> str:
    """`text` is one JSON document with the fields of `TrialBalanceRequest`. Return one JSON document with the
    fields of `TrialBalance`. Raise ValueError to reject the trial balance."""
    req = _parse(text)

    counted = [e for e in req.entries
               if e.status == "posted" and req.period_start <= e.posting_date <= req.period_end]

    seen = set()
    for e in counted:
        if e.entry_number in seen:
            raise ValueError("duplicate entry number")
        seen.add(e.entry_number)
        if not e.lines:
            raise ValueError("entry without lines")
        curs = {ln.amount.currency for ln in e.lines}
        if len(curs) != 1:
            raise ValueError("entry in more than one currency")
        d = sum((ln.amount.amount for ln in e.lines if ln.side == "D"), Decimal(0))
        c = sum((ln.amount.amount for ln in e.lines if ln.side == "C"), Decimal(0))
        if d != c:
            raise ValueError("entry does not balance")

    opening: dict = {}
    debit: dict = {}
    credit: dict = {}
    posted_keys = set()

    for ob in req.opening_balances:
        k = (ob.account, ob.balance.currency)
        opening[k] = opening.get(k, Decimal(0)) + ob.balance.amount

    for e in counted:
        for ln in e.lines:
            k = (ln.account, ln.amount.currency)
            posted_keys.add(k)
            target = debit if ln.side == "D" else credit
            target[k] = target.get(k, Decimal(0)) + ln.amount.amount

    keys = set(posted_keys)
    for k, v in opening.items():
        if v != 0:
            keys.add(k)

    rows = []
    tot_d: dict = {}
    tot_c: dict = {}
    for k in sorted(keys, key=lambda k: (_acct_key(k[0]), k[1])):
        acct, cur = k
        o = opening.get(k, Decimal(0))
        d = debit.get(k, Decimal(0))
        c = credit.get(k, Decimal(0))
        cl = o + d - c
        rows.append({
            "account": acct,
            "currency": cur,
            "opening": _fmt(o, cur),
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

    return json.dumps({"rows": rows, "totals": totals, "posted_entries": len(counted)})
