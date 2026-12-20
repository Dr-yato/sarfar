"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: output_vat_19, output_vat_7, tax_free_sales, acquisition_vat, input_vat, balance.
A document row is [kind, credit_note, rate, net, vat, deductible]."""

FIELDS = ["output_vat_19", "output_vat_7", "tax_free_sales", "acquisition_vat", "input_vat", "balance"]


def b(x):
    return "true" if x else "false"


def sfr_body(inp, dec):
    docs = ", ".join(f'Document(kind: "{k}", credit_note: {b(c)}, rate: {r}, net: money({dec(n)}, "EUR"), '
                     f'vat: money({dec(v)}, "EUR"), deductible: {b(dd)})' for k, c, r, n, v, dd in inp["documents"])
    out = "".join(f"    echo(amount(r.{f}))\n" for f in FIELDS)
    return f"    documents: [Document] := [{docs}]\n    r := vat_return(documents)\n" + out


def py_call(inp):
    docs = ", ".join(f'S.Document("{k}", {c}, {r}, Decimal("{n}"), Decimal("{v}"), {dd})'
                     for k, c, r, n, v, dd in inp["documents"])
    fields = ", ".join(f"v.{f}" for f in FIELDS)
    return f"v = S.vat_return([{docs}]); r = [{fields}]"
