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


CENT = Decimal("0.01")
ZERO = Decimal("0.00")


def _sign(doc: Document) -> Decimal:
    return Decimal(-1) if doc.credit_note else Decimal(1)


def _eu_vat(doc: Document) -> Decimal:
    """German VAT on an EU purchase: net times the German rate, rounded commercially to the cent."""
    return (doc.net * Decimal(doc.rate) / Decimal(100)).quantize(CENT, rounding=ROUND_HALF_UP)


def vat_return(documents: list[Document]) -> VatReturn:
    """Every amount in the result is in EUR."""
    output_19 = ZERO
    output_7 = ZERO
    tax_free = ZERO
    acquisition = ZERO
    input_vat = ZERO

    for doc in documents:
        s = _sign(doc)
        if doc.kind == "sale":
            if doc.rate == 0:
                tax_free += s * doc.net
            elif doc.rate == 19:
                output_19 += s * doc.vat
            elif doc.rate == 7:
                output_7 += s * doc.vat
            else:
                raise ValueError(f"unsupported sales rate: {doc.rate}")
        elif doc.kind == "purchase":
            if doc.deductible:
                input_vat += s * doc.vat
        elif doc.kind == "eu_purchase":
            acq = s * _eu_vat(doc)
            acquisition += acq
            if doc.deductible:
                input_vat += acq
        else:
            raise ValueError(f"unknown document kind: {doc.kind}")

    output_19 = output_19.quantize(CENT)
    output_7 = output_7.quantize(CENT)
    tax_free = tax_free.quantize(CENT)
    acquisition = acquisition.quantize(CENT)
    input_vat = input_vat.quantize(CENT)
    balance = (output_19 + output_7 + acquisition - input_vat).quantize(CENT)

    return VatReturn(
        output_vat_19=output_19,
        output_vat_7=output_7,
        tax_free_sales=tax_free,
        acquisition_vat=acquisition,
        input_vat=input_vat,
        balance=balance,
    )
