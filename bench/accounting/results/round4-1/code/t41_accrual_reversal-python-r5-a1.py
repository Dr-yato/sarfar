import json
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation, localcontext

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


@dataclass
class Receipt:
    received: date
    quantity: int            # negative for a return to the supplier


@dataclass
class SupplierInvoice:
    invoice_number: str
    posted: date
    quantity: int            # negative for a credit note
    amount: Decimal          # EUR, as invoiced
    final_invoice: bool      # the supplier will bill nothing more for this line


@dataclass
class PoLine:
    po_number: str
    line_no: int
    expense_account: str
    price: Decimal           # EUR, the order price for `price_unit` units
    price_unit: int          # above zero
    receipts: list[Receipt]
    invoices: list[SupplierInvoice]

    def __post_init__(self):
        if self.price_unit <= 0:
            raise ValueError("the price unit must be above zero")


@dataclass
class AccrualRequest:        # the document that comes in
    period_end: date
    accrual_account: str
    po_lines: list[PoLine]


@dataclass
class AccruedLine:
    po_number: str
    line_no: int
    quantity: int
    amount: Decimal          # EUR


@dataclass
class Posting:
    account: str
    side: str                # "D" for debit, "C" for credit
    amount: Decimal          # EUR


@dataclass
class JournalEntry:
    posting_date: date
    lines: list[Posting]


@dataclass
class AccrualRun:            # the document to return
    accrued: list[AccruedLine]   # in the order of `po_lines`
    accrual: JournalEntry
    reversal: JournalEntry


def _no_dups(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key: " + str(k))
        d[k] = v
    return d


def _obj(v, name):
    if not isinstance(v, dict):
        raise ValueError(name + " must be an object")
    return v


def _get(d, key):
    if key not in d:
        raise ValueError("missing field: " + key)
    return d[key]


def _str(v, name):
    if not isinstance(v, str) or not v:
        raise ValueError(name + " must be a non-empty string")
    return v


def _int(v, name):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(name + " must be a whole number")
    return v


def _date(v, name):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(name + " must be a date")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(name + " must be a date")


def _money(v, name):
    o = _obj(v, name)
    if o.get("currency") != "EUR":
        raise ValueError(name + " must be in EUR")
    a = o.get("amount")
    if not isinstance(a, str):
        raise ValueError(name + " amount must be a string")
    try:
        d = Decimal(a)
    except InvalidOperation:
        raise ValueError(name + " amount invalid")
    if not d.is_finite():
        raise ValueError(name + " amount invalid")
    return d


def _list(v, name):
    if not isinstance(v, list):
        raise ValueError(name + " must be a list")
    return v


def _parse(text: str) -> AccrualRequest:
    doc = _obj(json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups), "document")
    period_end = _date(_get(doc, "period_end"), "period_end")
    acct = _str(_get(doc, "accrual_account"), "accrual_account")
    lines = []
    for raw in _list(_get(doc, "po_lines"), "po_lines"):
        r = _obj(raw, "po line")
        receipts = []
        for x in _list(_get(r, "receipts"), "receipts"):
            x = _obj(x, "receipt")
            receipts.append(Receipt(_date(_get(x, "received"), "received"),
                                    _int(_get(x, "quantity"), "quantity")))
        invoices = []
        for x in _list(_get(r, "invoices"), "invoices"):
            x = _obj(x, "invoice")
            fin = _get(x, "final_invoice")
            if not isinstance(fin, bool):
                raise ValueError("final_invoice must be a boolean")
            invoices.append(SupplierInvoice(
                _str(_get(x, "invoice_number"), "invoice_number"),
                _date(_get(x, "posted"), "posted"),
                _int(_get(x, "quantity"), "quantity"),
                _money(_get(x, "amount"), "invoice amount"),
                fin))
        lines.append(PoLine(
            _str(_get(r, "po_number"), "po_number"),
            _int(_get(r, "line_no"), "line_no"),
            _str(_get(r, "expense_account"), "expense_account"),
            _money(_get(r, "price"), "price"),
            _int(_get(r, "price_unit"), "price_unit"),
            receipts, invoices))
    return AccrualRequest(period_end, acct, lines)


def _m(d: Decimal) -> dict:
    return {"amount": str(d.quantize(Decimal("0.01"))), "currency": "EUR"}


def _acct_key(a: str):
    return (0, int(a), a) if a.isdigit() else (1, 0, a)


def _entry(d: date, lines: list[Posting]) -> dict:
    return {
        "posting_date": d.isoformat(),
        "lines": [{"account": p.account, "side": p.side, "amount": _m(p.amount)} for p in lines],
    }


def accrue_uninvoiced(text: str) -> str:
    """`text` is one JSON document with the fields of `AccrualRequest`. Return one JSON document with the
    fields of `AccrualRun`."""
    req = _parse(text)
    cent = Decimal("0.01")
    accrued: list[AccruedLine] = []
    by_account: dict[str, Decimal] = {}
    for ln in req.po_lines:
        received = sum(r.quantity for r in ln.receipts if r.received <= req.period_end)
        inv = [i for i in ln.invoices if i.posted <= req.period_end]
        invoiced = sum(i.quantity for i in inv)
        if any(i.final_invoice for i in inv):
            continue
        qty = received - invoiced
        if qty <= 0:
            continue
        with localcontext() as ctx:
            ctx.prec = 60
            amt = (ln.price * qty / ln.price_unit).quantize(cent, rounding=ROUND_HALF_UP)
        accrued.append(AccruedLine(ln.po_number, ln.line_no, qty, amt))
        by_account[ln.expense_account] = by_account.get(ln.expense_account, Decimal(0)) + amt

    debits = [Posting(a, "D", by_account[a]) for a in sorted(by_account, key=_acct_key)]
    credits: list[Posting] = []
    if debits:
        total = sum((p.amount for p in debits), Decimal(0))
        credits = [Posting(req.accrual_account, "C", total)]
    acc_lines = debits + credits
    rev_lines = [Posting(p.account, "C" if p.side == "D" else "D", p.amount) for p in acc_lines]

    run = {
        "accrued": [
            {"po_number": a.po_number, "line_no": a.line_no, "quantity": a.quantity, "amount": _m(a.amount)}
            for a in accrued
        ],
        "accrual": _entry(req.period_end, acc_lines),
        "reversal": _entry(req.period_end + timedelta(days=1), rev_lines),
    }
    return json.dumps(run)
