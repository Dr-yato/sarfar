"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `withheld transferred` per payment."""


def sfr_body(inp, dec):
    ps = ", ".join(f'Payment(supplier: "{s}", date: "{d}", fee: money({dec(f)}, "EUR"), vat: money({dec(v)}, "EUR"))'
                   for s, d, f, v in inp["payments"])
    cs = ", ".join(f'Certificate(supplier: "{s}", valid_from: "{a}", valid_until: "{b}")' for s, a, b in inp["certificates"])
    return (f"    payments: [Payment] := [{ps}]\n"
            f"    certificates: [Certificate] := [{cs}]\n"
            "    r := withholding(payments, certificates)\n"
            "    for p in &r {\n"
            '        echo("{amount(p.withheld)} {amount(p.transferred)}")\n'
            "    }\n")


def py_call(inp):
    ps = ", ".join(f'S.Payment("{s}", "{d}", Decimal("{f}"), Decimal("{v}"))' for s, d, f, v in inp["payments"])
    cs = ", ".join(f'S.Certificate("{s}", "{a}", "{b}")' for s, a, b in inp["certificates"])
    return f'r = [f"{{p.withheld}} {{p.transferred}}" for p in S.withholding([{ps}], [{cs}])]'
