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
_ZERO = Decimal("0")
_VALID_RATES = (0, 7, 19)


def _cents(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def _sign(doc: Document) -> Decimal:
    return Decimal("-1") if doc.credit_note else Decimal("1")


def vat_return(documents: list[Document]) -> VatReturn:
    """Every amount in the result is in EUR."""
    output = {19: _ZERO, 7: _ZERO}
    tax_free = _ZERO
    acquisition = _ZERO
    input_vat = _ZERO

    for doc in documents:
        if doc.rate not in _VALID_RATES:
            raise ValueError(f"unsupported VAT rate: {doc.rate}")
        s = _sign(doc)

        if doc.kind == "sale":
            if doc.rate == 0:
                tax_free += s * doc.net
            else:
                output[doc.rate] += s * doc.vat

        elif doc.kind == "purchase":
            if doc.deductible:
                input_vat += s * doc.vat

        elif doc.kind == "eu_purchase":
            # No VAT is printed on EU invoices: the German VAT is computed from the net.
            acq_vat = _cents(doc.net * Decimal(doc.rate) / Decimal(100))
            acquisition += s * acq_vat
            if doc.deductible:
                input_vat += s * acq_vat

        else:
            raise ValueError(f"unknown document kind: {doc.kind}")

    output_19 = _cents(output[19])
    output_7 = _cents(output[7])
    tax_free_c = _cents(tax_free)
    acquisition_c = _cents(acquisition)
    input_c = _cents(input_vat)
    balance = _cents(output_19 + output_7 + acquisition_c - input_c)

    return VatReturn(
        output_vat_19=output_19,
        output_vat_7=output_7,
        tax_free_sales=tax_free_c,
        acquisition_vat=acquisition_c,
        input_vat=input_c,
        balance=balance,
    )
