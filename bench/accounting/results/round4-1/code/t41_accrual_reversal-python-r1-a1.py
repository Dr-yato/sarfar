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


def _obj(v, what):
    if not isinstance(v, dict):
        raise ValueError(f"{what} must be an object")
    return v


def _list(v, what):
    if not isinstance(v, list):
        raise ValueError(f"{what} must be a list")
    return v


def _str(v, what):
    if not isinstance(v, str) or not v:
        raise ValueError(f"{what} must be a non-empty string")
    return v


def _int(v, what):
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(f"{what} must be a whole number")
    return v


def _bool(v, what):
    if not isinstance(v, bool):
        raise ValueError(f"{what} must be a boolean")
    return v


def _date(v, what):
    s = _str(v, what)
    if len(s) != 10:
        raise ValueError(f"{what} must be YYYY-MM-DD")
    try:
        return date.fromisoformat(s)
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
        d = Decimal(a)
    except InvalidOperation:
        raise ValueError(f"{what} amount is not a number")
    if not d.is_finite():
        raise ValueError(f"{what} amount is not finite")
    return d


def _no_dups(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key " + k)
        d[k] = v
    return d


def _parse(text: str) -> AccrualRequest:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except RecursionError:
        raise ValueError("document too deep")
    doc = _obj(doc, "document")
    period_end = _date(doc.get("period_end"), "period_end")
    acct = _str(doc.get("accrual_account"), "accrual_account")
    lines = []
    for i, l in enumerate(_list(doc.get("po_lines"), "po_lines")):
        l = _obj(l, "po line")
        receipts = []
        for r in _list(l.get("receipts"), "receipts"):
            r = _obj(r, "receipt")
            receipts.append(Receipt(_date(r.get("received"), "received"),
                                    _int(r.get("quantity"), "receipt quantity")))
        invoices = []
        for inv in _list(l.get("invoices"), "invoices"):
            inv = _obj(inv, "invoice")
            invoices.append(SupplierInvoice(
                _str(inv.get("invoice_number"), "invoice_number"),
                _date(inv.get("posted"), "posted"),
                _int(inv.get("quantity"), "invoice quantity"),
                _money(inv.get("amount"), "invoice amount"),
                _bool(inv.get("final_invoice"), "final_invoice")))
        lines.append(PoLine(
            _str(l.get("po_number"), "po_number"),
            _int(l.get("line_no"), "line_no"),
            _str(l.get("expense_account"), "expense_account"),
            _money(l.get("price"), "price"),
            _int(l.get("price_unit"), "price_unit"),
            receipts, invoices))
    return AccrualRequest(period_end, acct, lines)


def _acct_key(a: str):
    if a.isascii() and a.isdigit():
        return (0, int(a), a)
    return (1, 0, a)


def _m(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}


def _entry(d: date, lines: list[Posting]) -> dict:
    return {
        "posting_date": d.isoformat(),
        "lines": [{"account": p.account, "side": p.side, "amount": _m(p.amount)}
                  for p in lines],
    }


def accrue_uninvoiced(text: str) -> str:
    """`text` is one JSON document with the fields of `AccrualRequest`. Return one JSON document with the
    fields of `AccrualRun`."""
    req = _parse(text)
    end = req.period_end

    accrued: list[AccruedLine] = []
    by_account: dict[str, Decimal] = {}

    for line in req.po_lines:
        received = sum(r.quantity for r in line.receipts if r.received <= end)
        period_invoices = [i for i in line.invoices if i.posted <= end]
        if any(i.final_invoice for i in period_invoices):
            continue
        invoiced = sum(i.quantity for i in period_invoices)
        qty = received - invoiced
        if qty <= 0:
            continue
        with localcontext() as ctx:
            ctx.prec = 60
            raw = Decimal(qty) * line.price / Decimal(line.price_unit)
            amount = raw.quantize(CENT, rounding=ROUND_HALF_UP)
        accrued.append(AccruedLine(line.po_number, line.line_no, qty, amount))
        by_account[line.expense_account] = by_account.get(line.expense_account, Decimal(0)) + amount

    debit_lines = [Posting(a, "D", by_account[a]) for a in sorted(by_account, key=_acct_key)]
    credit_lines: list[Posting] = []
    accrual_lines: list[Posting] = []
    reversal_lines: list[Posting] = []
    if accrued:
        total = sum((p.amount for p in debit_lines), Decimal(0))
        accrual_lines = debit_lines + [Posting(req.accrual_account, "C", total)]
        reversal_lines = [Posting(p.account, "C" if p.side == "D" else "D", p.amount)
                          for p in accrual_lines]

    run = AccrualRun(
        accrued,
        JournalEntry(end, accrual_lines),
        JournalEntry(end + timedelta(days=1), reversal_lines),
    )

    out = {
        "accrued": [{"po_number": a.po_number, "line_no": a.line_no,
                     "quantity": a.quantity, "amount": _m(a.amount)}
                    for a in run.accrued],
        "accrual": _entry(run.accrual.posting_date, run.accrual.lines),
        "reversal": _entry(run.reversal.posting_date, run.reversal.lines),
    }
    return json.dumps(out)
