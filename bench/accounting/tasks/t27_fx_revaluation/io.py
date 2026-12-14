"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `number value_eur difference` per item, one line `currency gains losses` per currency,
then one line `total_gains total_losses`, or ERROR.
An item row is [number, kind, currency, amount, booked_eur, due]."""


def sfr_body(inp, dec):
    items = ", ".join(f'OpenItem(number: {n}, kind: "{k}", amount: money({dec(a)}, "{c}"), booked_eur: money({dec(b)}, "EUR"), due: "{d}")'
                      for n, k, c, a, b, d in inp["items"])
    rates = ", ".join(f'"{k}": {dec(x)}' for k, x in inp["rates"].items())
    return (f"    items: [OpenItem] := [{items}]\n"
            f"    rates: Map[string, decimal] := {{{rates}}}\n"
            f'    match revalue("{inp["closing_date"]}", items, rates) {{\n'
            "        Ok(value) {\n            for l in &value.items {\n"
            '                echo("{l.number} {amount(l.value_eur)} {amount(l.difference)}")\n            }\n'
            "            for c in &value.currencies {\n"
            '                echo("{c.currency} {amount(c.gains)} {amount(c.losses)}")\n            }\n'
            '            echo("{amount(value.total_gains)} {amount(value.total_losses)}")\n        }\n'
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    items = ", ".join(f'S.OpenItem({n}, "{k}", Decimal("{a}"), "{c}", Decimal("{b}"), "{d}")' for n, k, c, a, b, d in inp["items"])
    rates = ", ".join(f'"{k}": Decimal("{x}")' for k, x in inp["rates"].items())
    return (f'v = S.revalue("{inp["closing_date"]}", [{items}], {{{rates}}}); '
            'r = [f"{l.number} {l.value_eur} {l.difference}" for l in v.items] + '
            '[f"{c.currency} {c.gains} {c.losses}" for c in v.currencies] + [f"{v.total_gains} {v.total_losses}"]')
