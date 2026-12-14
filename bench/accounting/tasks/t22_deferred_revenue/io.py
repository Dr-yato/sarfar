"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `YYYY-MM revenue` per month, then `refund amount`."""


def sfr_body(inp, dec):
    return (f'    s := revenue_schedule(money({dec(inp["invoice"])}, "EUR"), "{inp["start"]}", "{inp["end"]}", "{inp["last"]}")\n'
            "    for m in &s.months {\n"
            '        echo("{m.month} {amount(m.revenue)}")\n'
            "    }\n"
            '    echo("refund {amount(s.refund)}")\n')


def py_call(inp):
    return (f's = S.revenue_schedule(Decimal("{inp["invoice"]}"), "{inp["start"]}", "{inp["end"]}", "{inp["last"]}"); '
            'r = [f"{m.month} {m.revenue}" for m in s.months] + [f"refund {s.refund}"]')
