from dataclasses import dataclass
from decimal import Decimal
from decimal import ROUND_HALF_UP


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


def _cents(amount: Decimal) -> Decimal:
    return amount.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)


def vat_return(documents: list[Document]) -> VatReturn:
    """Every amount in the result is in EUR."""
    output_19 = Decimal("0.00")
    output_7 = Decimal("0.00")
    tax_free = Decimal("0.00")
    acquisition = Decimal("0.00")
    input_vat = Decimal("0.00")

    for doc in documents:
        sign = Decimal(-1) if doc.credit_note else Decimal(1)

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
                raise ValueError(f"unsupported purchase rate: {doc.rate}")
            amount = sign * _cents(doc.net * doc.rate / 100)
            acquisition += amount
            if doc.deductible:
                input_vat += amount

        else:
            raise ValueError(f"unknown document kind: {doc.kind}")

    balance = output_19 + output_7 + acquisition - input_vat

    return VatReturn(
        output_vat_19=output_19,
        output_vat_7=output_7,
        tax_free_sales=tax_free,
        acquisition_vat=acquisition,
        input_vat=input_vat,
        balance=balance,
    )
