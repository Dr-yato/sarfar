from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Document:
    kind: str
    credit_note: bool
    rate: int
    net: Decimal
    vat: Decimal
    deductible: bool


@dataclass
class VatReturn:
    output_vat_19: Decimal
    output_vat_7: Decimal
    tax_free_sales: Decimal
    acquisition_vat: Decimal
    input_vat: Decimal
    balance: Decimal


def vat_return(documents: list[Document]) -> VatReturn:
    z = Decimal("0.00")
    out19, out7, free, acq, inp = z, z, z, z, z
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
        else:  # eu_purchase
            v = (d.net * d.rate / 100).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
            acq += sign * v
            if d.deductible:
                inp += sign * v
    return VatReturn(out19, out7, free, acq, inp, out19 + out7 + acq - inp)
