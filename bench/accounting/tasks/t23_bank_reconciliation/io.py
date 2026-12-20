"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `id invoices charges` per statement line (invoices joined by commas, `-` when
unmatched), then `open` with the invoices left open (`-` for none), then `charges total`."""


def sfr_body(inp, dec):
    ls = ", ".join(f'StatementLine(id: {i}, received: money({dec(a)}, "EUR"), reference: "{ref}")' for i, a, ref in inp["lines"])
    inv = ", ".join(f'OpenInvoice(number: "{n}", open_amount: money({dec(a)}, "EUR"))' for n, a in inp["invoices"])
    return (f"    payments: [StatementLine] := [{ls}]\n"
            f"    invoices: [OpenInvoice] := [{inv}]\n"
            "    r := reconcile(payments, invoices)\n"
            "    for m in &r.lines {\n"
            '        mut names := join(clone(m.invoices), ",")\n'
            '        if names == "" {\n            names = "-"\n        }\n'
            '        echo("{m.id} {names} {amount(m.charges)}")\n'
            "    }\n"
            '    mut left := join(clone(r.still_open), ",")\n'
            '    if left == "" {\n        left = "-"\n    }\n'
            '    echo("open {left}")\n'
            '    echo("charges {amount(r.charges)}")\n')


def py_call(inp):
    ls = ", ".join(f'S.StatementLine({i}, Decimal("{a}"), "{ref}")' for i, a, ref in inp["lines"])
    inv = ", ".join(f'S.OpenInvoice("{n}", Decimal("{a}"))' for n, a in inp["invoices"])
    return (f"x = S.reconcile([{ls}], [{inv}]); "
            'r = [f"{m.id} {\',\'.join(m.invoices) or \'-\'} {m.charges}" for m in x.lines] + '
            '[f"open {\',\'.join(x.still_open) or \'-\'}", f"charges {x.charges}"]')
