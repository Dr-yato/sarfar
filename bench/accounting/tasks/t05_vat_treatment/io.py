"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: treatment, net_19, net_7, net_0, vat_19, vat_7, net, vat, gross."""

FIELDS = ["net_19", "net_7", "net_0", "vat_19", "vat_7", "net", "vat", "gross"]


def sfr_body(inp, dec):
    lines = ", ".join(f'InvoiceLine(net: money({dec(n)}, "EUR"), category: "{c}")' for n, c in inp["lines"])
    out = "".join(f"    echo(amount(r.{f}))\n" for f in FIELDS)
    return (f"    lines: [InvoiceLine] := [{lines}]\n"
            f'    r := vat_invoice("{inp["country"]}", "{inp["vat_id"]}", lines, money({dec(inp["shipping"])}, "EUR"))\n'
            "    echo(r.treatment)\n" + out)


def py_call(inp):
    lines = ", ".join(f'S.InvoiceLine(Decimal("{n}"), "{c}")' for n, c in inp["lines"])
    fields = ", ".join(f"v.{f}" for f in FIELDS)
    return (f'v = S.vat_invoice("{inp["country"]}", "{inp["vat_id"]}", [{lines}], Decimal("{inp["shipping"]}")); '
            f"r = [v.treatment, {fields}]")
