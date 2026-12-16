"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `kind customer date total id,id,...` per report (nothing when there is none).
A deposit row is [id, customer, date, amount]."""


def sfr_body(inp, dec):
    deps = ", ".join(f'CashDeposit(id: "{i}", customer: "{c}", date: "{d}", amount: money({dec(a)}, "EUR"))'
                     for i, c, d, a in inp["deposits"])
    return (f"    deposits: [CashDeposit] := [{deps}]\n"
            f'    reports := cash_reports(deposits, money({dec(inp["threshold"])}, "EUR"), {inp["window"]})\n'
            "    for rep in &reports {\n"
            '        ids := join(clone(rep.deposit_ids), ",")\n'
            '        echo("{rep.kind} {rep.customer} {rep.date} {amount(rep.total)} {ids}")\n'
            "    }\n")


def py_call(inp):
    deps = ", ".join(f'S.CashDeposit("{i}", "{c}", "{d}", Decimal("{a}"))' for i, c, d, a in inp["deposits"])
    return (f'r = [f"{{x.kind}} {{x.customer}} {{x.date}} {{x.total}} {{\',\'.join(x.deposit_ids)}}" '
            f'for x in S.cash_reports([{deps}], Decimal("{inp["threshold"]}"), {inp["window"]})]')
