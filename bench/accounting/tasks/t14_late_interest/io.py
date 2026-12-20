"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `number days_late interest fee` per invoice, then the total.
An invoice row is [number, amount, due_date, [[date, amount], ...]]."""


def sfr_body(inp, dec):
    invs = ", ".join(
        f'Invoice(number: {n}, amount: money({dec(a)}, "EUR"), due_date: "{due}", payments: ['
        + ", ".join(f'Payment(date: "{d}", amount: money({dec(x)}, "EUR"))' for d, x in pays) + "])"
        for n, a, due, pays in inp["invoices"])
    return (f"    invoices: [Invoice] := [{invs}]\n"
            f'    r := late_charges(invoices, {dec(inp["rate"])})\n'
            "    for l in &r.lines {\n"
            '        echo("{l.number} {l.days_late} {amount(l.interest)} {amount(l.fee)}")\n'
            "    }\n"
            "    echo(amount(r.total))\n")


def py_call(inp):
    invs = ", ".join(
        f'S.Invoice({n}, Decimal("{a}"), "{due}", ['
        + ", ".join(f'S.Payment("{d}", Decimal("{x}"))' for d, x in pays) + "])"
        for n, a, due, pays in inp["invoices"])
    return (f'c = S.late_charges([{invs}], Decimal("{inp["rate"]}")); '
            'r = [f"{l.number} {l.days_late} {l.interest} {l.fee}" for l in c.lines] + [c.total]')
