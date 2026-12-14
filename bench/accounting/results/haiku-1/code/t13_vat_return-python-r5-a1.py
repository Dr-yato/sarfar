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
_ZERO = Decimal("0.00")


def _cents(value: Decimal) -> Decimal:
    return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def _eu_vat(doc: Document) -> Decimal:
    """German VAT for an EU document, which prints no VAT: net * rate, rounded commercially to the cent."""
    return _cents(doc.net * Decimal(doc.rate) / Decimal(100))


def vat_return(documents: list[Document]) -> VatReturn:
    """Every amount in the result is in EUR."""
    output_19 = _ZERO
    output_7 = _ZERO
    tax_free = _ZERO
    acquisition = _ZERO
    input_vat = _ZERO

    for doc in documents:
        sign = -1 if doc.credit_note else 1

        if doc.kind == "sale":
            if doc.rate == 0:
                tax_free += sign * doc.net
            elif doc.rate == 19:
                output_19 += sign * doc.vat
            elif doc.rate == 7:
                output_7 += sign * doc.vat
            else:
                raise ValueError(f"unsupported sales rate: {doc.rate}")

        elif doc.kind == "purchase":
            if doc.deductible:
                input_vat += sign * doc.vat

        elif doc.kind == "eu_purchase":
            if doc.rate not in (0, 7, 19):
                raise ValueError(f"unsupported rate for EU purchase: {doc.rate}")
            vat = _eu_vat(doc)
            acquisition += sign * vat
            if doc.deductible:
                input_vat += sign * vat

        else:
            raise ValueError(f"unknown document kind: {doc.kind}")

    output_19 = _cents(output_19)
    output_7 = _cents(output_7)
    tax_free = _cents(tax_free)
    acquisition = _cents(acquisition)
    input_vat = _cents(input_vat)
    balance = _cents(output_19 + output_7 + acquisition - input_vat)

    return VatReturn(
        output_vat_19=output_19,
        output_vat_7=output_7,
        tax_free_sales=tax_free,
        acquisition_vat=acquisition,
        input_vat=input_vat,
        balance=balance,
    )
