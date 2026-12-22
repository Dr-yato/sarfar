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


CENT = Decimal("0.01")


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError(f"duplicate key {k}")
        d[k] = v
    return d


def _obj(v, what):
    if not isinstance(v, dict):
        raise ValueError(f"{what} must be an object")
    return v


def _get(d, k):
    if k not in d:
        raise ValueError(f"missing field {k}")
    return d[k]


def _str(v, what):
    if not isinstance(v, str) or not v:
        raise ValueError(f"{what} must be a non-empty string")
    return v


def _int(v, what):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(f"{what} must be an integer")
    return v


def _bool(v, what):
    if not isinstance(v, bool):
        raise ValueError(f"{what} must be a boolean")
    return v


def _date(v, what):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(f"{what} must be a date")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(f"{what} is not a valid date")


def _money(v, what):
    v = _obj(v, what)
    if _get(v, "currency") != "EUR":
        raise ValueError(f"{what} must be in EUR")
    a = _get(v, "amount")
    if not isinstance(a, str):
        raise ValueError(f"{what} amount must be a string")
    try:
        d = Decimal(a)
    except InvalidOperation:
        raise ValueError(f"{what} amount is not a number")
    if not d.is_finite():
        raise ValueError(f"{what} amount is not finite")
    return d


def _list(v, what):
    if not isinstance(v, list):
        raise ValueError(f"{what} must be a list")
    return v


def _parse(text: str) -> AccrualRequest:
    doc = _obj(json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs), "document")
    lines = []
    for i, p in enumerate(_list(_get(doc, "po_lines"), "po_lines")):
        p = _obj(p, "po line")
        receipts = []
        for r in _list(_get(p, "receipts"), "receipts"):
            r = _obj(r, "receipt")
            receipts.append(Receipt(_date(_get(r, "received"), "received"),
                                    _int(_get(r, "quantity"), "quantity")))
        invoices = []
        for inv in _list(_get(p, "invoices"), "invoices"):
            inv = _obj(inv, "invoice")
            invoices.append(SupplierInvoice(
                _str(_get(inv, "invoice_number"), "invoice_number"),
                _date(_get(inv, "posted"), "posted"),
                _int(_get(inv, "quantity"), "quantity"),
                _money(_get(inv, "amount"), "invoice amount"),
                _bool(_get(inv, "final_invoice"), "final_invoice"),
            ))
        lines.append(PoLine(
            _str(_get(p, "po_number"), "po_number"),
            _int(_get(p, "line_no"), "line_no"),
            _str(_get(p, "expense_account"), "expense_account"),
            _money(_get(p, "price"), "price"),
            _int(_get(p, "price_unit"), "price_unit"),
            receipts,
            invoices,
        ))
    return AccrualRequest(
        _date(_get(doc, "period_end"), "period_end"),
        _str(_get(doc, "accrual_account"), "accrual_account"),
        lines,
    )


def _acct_key(a: str):
    return (0, int(a), a) if a.isdigit() else (1, 0, a)


def _m(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def _entry(d: date, lines: list[Posting]) -> dict:
    return {
        "posting_date": d.isoformat(),
        "lines": [{"account": p.account, "side": p.side, "amount": _m(p.amount)} for p in lines],
    }


def accrue_uninvoiced(text: str) -> str:
    """`text` is one JSON document with the fields of `AccrualRequest`. Return one JSON document with the
    fields of `AccrualRun`."""
    req = _parse(text)
    end = req.period_end
    accrued: list[AccruedLine] = []
    by_account: dict[str, Decimal] = {}

    for ln in req.po_lines:
        received = sum(r.quantity for r in ln.receipts if r.received <= end)
        period_invs = [i for i in ln.invoices if i.posted <= end]
        if any(i.final_invoice for i in period_invs):
            continue
        invoiced = sum(i.quantity for i in period_invs)
        qty = received - invoiced
        if qty <= 0:
            continue
        with localcontext() as ctx:
            ctx.prec = 100
            amount = (ln.price * qty / ln.price_unit).quantize(CENT, rounding=ROUND_HALF_UP)
        accrued.append(AccruedLine(ln.po_number, ln.line_no, qty, amount))
        by_account[ln.expense_account] = by_account.get(ln.expense_account, Decimal(0)) + amount

    expense = [(a, by_account[a]) for a in sorted(by_account, key=_acct_key)]
    total = sum((v for _, v in expense), Decimal(0))

    if accrued:
        acc_lines = [Posting(a, "D", v) for a, v in expense] + [Posting(req.accrual_account, "C", total)]
        rev_lines = [Posting(a, "C", v) for a, v in expense] + [Posting(req.accrual_account, "D", total)]
    else:
        acc_lines, rev_lines = [], []

    out = {
        "accrued": [
            {"po_number": a.po_number, "line_no": a.line_no, "quantity": a.quantity, "amount": _m(a.amount)}
            for a in accrued
        ],
        "accrual": _entry(end, acc_lines),
        "reversal": _entry(end + timedelta(days=1), rev_lines),
    }
    return json.dumps(out)
