import json
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation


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


def _reject_dupes(pairs):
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


def _list(v, what):
    if not isinstance(v, list):
        raise ValueError(f"{what} must be an array")
    return v


def _str(v, what):
    if not isinstance(v, str) or not v:
        raise ValueError(f"{what} must be a non-empty string")
    return v


def _int(v, what):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(f"{what} must be a whole number")
    return v


def _date(v, what):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(f"{what} must be a date")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(f"{what} must be a date")


def _money(v, what):
    o = _obj(v, what)
    if o.get("currency") != "EUR":
        raise ValueError(f"{what} must be in EUR")
    a = o.get("amount")
    if not isinstance(a, str):
        raise ValueError(f"{what} amount must be a string")
    try:
        d = Decimal(a)
    except (InvalidOperation, ValueError):
        raise ValueError(f"{what} amount invalid")
    if not d.is_finite():
        raise ValueError(f"{what} amount invalid")
    return d


def _parse(text: str) -> AccrualRequest:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_reject_dupes)
    except json.JSONDecodeError as e:
        raise ValueError(str(e))
    doc = _obj(doc, "document")
    lines = []
    for i, l in enumerate(_list(doc.get("po_lines"), "po_lines")):
        l = _obj(l, "po line")
        receipts = []
        for r in _list(l.get("receipts"), "receipts"):
            r = _obj(r, "receipt")
            receipts.append(Receipt(_date(r.get("received"), "received"),
                                    _int(r.get("quantity"), "quantity")))
        invoices = []
        for inv in _list(l.get("invoices"), "invoices"):
            inv = _obj(inv, "invoice")
            fi = inv.get("final_invoice")
            if not isinstance(fi, bool):
                raise ValueError("final_invoice must be a boolean")
            invoices.append(SupplierInvoice(
                _str(inv.get("invoice_number"), "invoice_number"),
                _date(inv.get("posted"), "posted"),
                _int(inv.get("quantity"), "quantity"),
                _money(inv.get("amount"), "invoice amount"),
                fi))
        lines.append(PoLine(
            _str(l.get("po_number"), "po_number"),
            _int(l.get("line_no"), "line_no"),
            _str(l.get("expense_account"), "expense_account"),
            _money(l.get("price"), "price"),
            _int(l.get("price_unit"), "price_unit"),
            receipts, invoices))
    return AccrualRequest(_date(doc.get("period_end"), "period_end"),
                          _str(doc.get("accrual_account"), "accrual_account"),
                          lines)


def _acct_key(a: str):
    return (0, int(a), a) if a.isdigit() else (1, 0, a)


def _m(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT, rounding=ROUND_HALF_UP)), "currency": "EUR"}


def _entry(e: JournalEntry) -> dict:
    return {
        "posting_date": e.posting_date.isoformat(),
        "lines": [{"account": p.account, "side": p.side, "amount": _m(p.amount)}
                  for p in e.lines],
    }


def accrue_uninvoiced(text: str) -> str:
    req = _parse(text)
    end = req.period_end
    accrued: list[AccruedLine] = []
    by_account: dict[str, Decimal] = {}

    for l in req.po_lines:
        received = sum(r.quantity for r in l.receipts if r.received <= end)
        period_inv = [i for i in l.invoices if i.posted <= end]
        invoiced = sum(i.quantity for i in period_inv)
        if any(i.final_invoice for i in period_inv):
            continue
        qty = received - invoiced
        if qty <= 0:
            continue
        amount = (l.price * qty / l.price_unit).quantize(CENT, rounding=ROUND_HALF_UP)
        accrued.append(AccruedLine(l.po_number, l.line_no, qty, amount))
        by_account[l.expense_account] = by_account.get(l.expense_account, Decimal(0)) + amount

    debit_lines: list[Posting] = []
    total = Decimal(0)
    for acct in sorted(by_account, key=_acct_key):
        debit_lines.append(Posting(acct, "D", by_account[acct]))
        total += by_account[acct]

    accrual_lines = list(debit_lines)
    reversal_lines = [Posting(p.account, "C", p.amount) for p in debit_lines]
    if debit_lines:
        accrual_lines.append(Posting(req.accrual_account, "C", total))
        reversal_lines.append(Posting(req.accrual_account, "D", total))

    run = AccrualRun(
        accrued,
        JournalEntry(end, accrual_lines),
        JournalEntry(end + timedelta(days=1), reversal_lines),
    )

    out = {
        "accrued": [{"po_number": a.po_number, "line_no": a.line_no,
                     "quantity": a.quantity, "amount": _m(a.amount)}
                    for a in run.accrued],
        "accrual": _entry(run.accrual),
        "reversal": _entry(run.reversal),
    }
    return json.dumps(out)
