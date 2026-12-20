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


def _cents(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def vat_return(documents: list[Document]) -> VatReturn:
    """Every amount in the result is in EUR."""
    out_19 = Decimal("0.00")
    out_7 = Decimal("0.00")
    tax_free = Decimal("0.00")
    acquisition = Decimal("0.00")
    input_vat = Decimal("0.00")

    for doc in documents:
        sign = -1 if doc.credit_note else 1

        if doc.kind == "sale":
            if doc.rate == 19:
                out_19 += sign * _cents(doc.vat)
            elif doc.rate == 7:
                out_7 += sign * _cents(doc.vat)
            elif doc.rate == 0:
                tax_free += sign * _cents(doc.net)
            else:
                raise ValueError(f"unsupported sales rate: {doc.rate}")

        elif doc.kind == "purchase":
            if doc.deductible:
                input_vat += sign * _cents(doc.vat)

        elif doc.kind == "eu_purchase":
            if doc.rate not in (19, 7, 0):
                raise ValueError(f"unsupported EU purchase rate: {doc.rate}")
            German_vat = _cents(doc.net * doc.rate / 100)
            acquisition += sign * German_vat
            if doc.deductible:
                input_vat += sign * German_vat

        else:
            raise ValueError(f"unknown document kind: {doc.kind}")

    out_19 = _cents(out_19)
    out_7 = _cents(out_7)
    tax_free = _cents(tax_free)
    acquisition = _cents(acquisition)
    input_vat = _cents(input_vat)
    balance = _cents(out_19 + out_7 + acquisition - input_vat)

    return VatReturn(
        output_vat_19=out_19,
        output_vat_7=out_7,
        tax_free_sales=tax_free,
        acquisition_vat=acquisition,
        input_vat=input_vat,
        balance=balance,
    )
