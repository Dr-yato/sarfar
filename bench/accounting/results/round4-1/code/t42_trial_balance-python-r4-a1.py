import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP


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


_ZERO_DP = {"JPY", "KRW", "VND", "CLP", "ISK", "UGX", "PYG", "XOF", "XAF", "XPF",
            "DJF", "GNF", "KMF", "RWF", "VUV"}
_THREE_DP = {"KWD", "BHD", "OMR", "JOD", "TND", "LYD", "IQD"}


def _places(cur: str) -> int:
    if cur in _ZERO_DP:
        return 0
    if cur in _THREE_DP:
        return 3
    return 2


def _quantum(cur: str) -> Decimal:
    return Decimal(1).scaleb(-_places(cur))


def _fmt(d: Decimal, cur: str) -> str:
    q = _quantum(cur)
    d = d.quantize(q, rounding=ROUND_HALF_UP)
    if d == 0:
        d = Decimal(0).quantize(q)
    return str(d)


def _money_out(d: Decimal, cur: str) -> dict:
    return {"amount": _fmt(d, cur), "currency": cur}


def _str(v, what: str) -> str:
    if not isinstance(v, str) or not v:
        raise ValueError(f"invalid {what}")
    return v


def _date(v, what: str) -> date:
    if not isinstance(v, str) or len(v) != 10 or v[4] != "-" or v[7] != "-":
        raise ValueError(f"invalid {what}")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(f"invalid {what}")


def _money(v, what: str) -> tuple[Decimal, str]:
    if not isinstance(v, dict):
        raise ValueError(f"invalid {what}")
    amt = v.get("amount")
    cur = v.get("currency")
    if not isinstance(amt, str) or not isinstance(cur, str):
        raise ValueError(f"invalid {what}")
    if len(cur) != 3 or not cur.isascii() or not cur.isalpha() or not cur.isupper():
        raise ValueError(f"invalid currency in {what}")
    try:
        d = Decimal(amt.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(f"invalid amount in {what}")
    if not d.is_finite():
        raise ValueError(f"invalid amount in {what}")
    if d != d.quantize(_quantum(cur)):
        raise ValueError(f"too many decimal places in {what}")
    return d, cur


def _no_dups(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _acct_key(a: str):
    if a.isascii() and a.isdigit():
        return (0, int(a), a)
    return (1, 0, a)


def trial_balance(text: str) -> str:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except (ValueError, TypeError, RecursionError):
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("invalid document")

    start = _date(doc.get("period_start"), "period_start")
    end = _date(doc.get("period_end"), "period_end")
    if start > end:
        raise ValueError("period start after end")

    ob_list = doc.get("opening_balances")
    entries = doc.get("entries")
    if not isinstance(ob_list, list) or not isinstance(entries, list):
        raise ValueError("invalid document")

    opening: dict[tuple[str, str], Decimal] = {}
    for ob in ob_list:
        if not isinstance(ob, dict):
            raise ValueError("invalid opening balance")
        acct = _str(ob.get("account"), "account")
        amt, cur = _money(ob.get("balance"), "opening balance")
        key = (acct, cur)
        opening[key] = opening.get(key, Decimal(0)) + amt

    debits: dict[tuple[str, str], Decimal] = {}
    credits: dict[tuple[str, str], Decimal] = {}
    touched: set[tuple[str, str]] = set()
    posted = 0

    for e in entries:
        if not isinstance(e, dict):
            raise ValueError("invalid entry")
        _str(e.get("entry_number"), "entry_number")
        pdate = _date(e.get("posting_date"), "posting_date")
        status = e.get("status")
        if status not in ("posted", "parked"):
            raise ValueError("invalid status")
        if status != "posted" or not (start <= pdate <= end):
            continue
        lines = e.get("lines")
        if not isinstance(lines, list) or not lines:
            raise ValueError("entry without lines")
        ecur = None
        dsum = Decimal(0)
        csum = Decimal(0)
        parsed = []
        for ln in lines:
            if not isinstance(ln, dict):
                raise ValueError("invalid line")
            acct = _str(ln.get("account"), "account")
            side = ln.get("side")
            if side not in ("D", "C"):
                raise ValueError("invalid side")
            amt, cur = _money(ln.get("amount"), "line amount")
            if ecur is None:
                ecur = cur
            elif cur != ecur:
                raise ValueError("entry in more than one currency")
            if side == "D":
                dsum += amt
            else:
                csum += amt
            parsed.append((acct, side, amt, cur))
        if dsum != csum:
            raise ValueError("entry does not balance")
        for acct, side, amt, cur in parsed:
            key = (acct, cur)
            touched.add(key)
            if side == "D":
                debits[key] = debits.get(key, Decimal(0)) + amt
            else:
                credits[key] = credits.get(key, Decimal(0)) + amt
        posted += 1

    keys = set(touched)
    for k, v in opening.items():
        if v != 0:
            keys.add(k)

    ordered = sorted(keys, key=lambda k: (_acct_key(k[0]), k[1]))
    rows = []
    tot_d: dict[str, Decimal] = {}
    tot_c: dict[str, Decimal] = {}
    for acct, cur in ordered:
        o = opening.get((acct, cur), Decimal(0))
        d = debits.get((acct, cur), Decimal(0))
        c = credits.get((acct, cur), Decimal(0))
        rows.append({
            "account": acct,
            "currency": cur,
            "opening": _money_out(o, cur),
            "debit": _money_out(d, cur),
            "credit": _money_out(c, cur),
            "closing": _money_out(o + d - c, cur),
        })
        tot_d[cur] = tot_d.get(cur, Decimal(0)) + d
        tot_c[cur] = tot_c.get(cur, Decimal(0)) + c

    totals = []
    for cur in sorted(tot_d):
        if tot_d[cur] != tot_c[cur]:
            raise ValueError("totals do not agree")
        totals.append({
            "currency": cur,
            "debit": _money_out(tot_d[cur], cur),
            "credit": _money_out(tot_c[cur], cur),
        })

    return json.dumps({"rows": rows, "totals": totals, "posted_entries": posted})
