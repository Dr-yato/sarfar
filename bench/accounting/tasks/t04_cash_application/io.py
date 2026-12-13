"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `number applied discount` per applied invoice, then the amount left on account."""


def sfr_body(inp, dec):
    items = ", ".join(
        f'OpenItem(number: {n}, kind: "{k}", date: "{d}", amount: money({dec(a)}, "EUR"), discount_pct: {dec(p)}, discount_days: {dd})'
        for n, k, d, a, p, dd in inp["items"])
    return (f"    items: [OpenItem] := [{items}]\n"
            f'    r := apply_payment(money({dec(inp["payment"])}, "EUR"), "{inp["date"]}", items)\n'
            "    for l in &r.lines {\n"
            '        echo("{l.number} {amount(l.applied)} {amount(l.discount)}")\n'
            "    }\n"
            "    echo(amount(r.left_on_account))\n")


def py_call(inp):
    items = ", ".join(f'S.OpenItem({n}, "{k}", "{d}", Decimal("{a}"), Decimal("{p}"), {dd})'
                      for n, k, d, a, p, dd in inp["items"])
    return (f'a = S.apply_payment(Decimal("{inp["payment"]}"), "{inp["date"]}", [{items}]); '
            'r = [f"{l.number} {l.applied} {l.discount}" for l in a.lines] + [a.left_on_account]')
