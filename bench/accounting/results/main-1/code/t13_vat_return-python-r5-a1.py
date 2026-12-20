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


def vat_return(documents: list[Document]) -> VatReturn:
    """Every amount in the result is in EUR."""
    cent = Decimal("0.01")
    out19 = Decimal("0.00")
    out7 = Decimal("0.00")
    free = Decimal("0.00")
    acq = Decimal("0.00")
    inp = Decimal("0.00")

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
            vat = (d.net * Decimal(d.rate) / Decimal(100)).quantize(
                cent, rounding=ROUND_HALF_UP
            )
            acq += sign * vat
            if d.deductible:
                inp += sign * vat
        else:
            raise ValueError(f"unknown document kind: {d.kind}")

    balance = out19 + out7 + acq - inp
    return VatReturn(
        output_vat_19=out19,
        output_vat_7=out7,
        tax_free_sales=free,
        acquisition_vat=acq,
        input_vat=inp,
        balance=balance,
    )
