from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Document:
    kind: str          # "sale" (ours), "purchase" (German supplier) or "eu_purchase" (supplier in another EU country)
    credit_note: bool  # True for a credit note, False for an invoice
    rate: int          # 19, 7 or 0
    net: Decimal       # EUR, positive, as printed
    vat: Decimal       # EUR, positive, as printed; 0 when no VAT is printed
    deductible: bool   # purchases only: False when the purchase is for the VAT-exempt rentals; always True on sales


@dataclass
class VatReturn:
    output_vat_19: Decimal
    output_vat_7: Decimal
    tax_free_sales: Decimal
    acquisition_vat: Decimal
    input_vat: Decimal
    balance: Decimal


_CENT = Decimal("0.01")


def _q(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


def vat_return(documents: list[Document]) -> VatReturn:
    """Every amount in the result is in EUR."""
    out19 = Decimal(0)
    out7 = Decimal(0)
    free = Decimal(0)
    acq = Decimal(0)
    inp = Decimal(0)

    for d in documents:
        sign = -1 if d.credit_note else 1
        if d.kind == "sale":
            if d.rate == 19:
                out19 += sign * d.vat
            elif d.rate == 7:
                out7 += sign * d.vat
            else:
                free += sign * d.net
        elif d.kind == "purchase":
            if d.deductible:
                inp += sign * d.vat
        elif d.kind == "eu_purchase":
            v = _q(d.net * Decimal(d.rate) / Decimal(100))
            acq += sign * v
            if d.deductible:
                inp += sign * v

    out19 = _q(out19)
    out7 = _q(out7)
    free = _q(free)
    acq = _q(acq)
    inp = _q(inp)
    balance = _q(out19 + out7 + acq - inp)
    return VatReturn(out19, out7, free, acq, inp, balance)
