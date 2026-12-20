"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: interest, exemption used, tax, surcharge, paid out; or ERROR."""


def sfr_body(inp, dec):
    return (f'    dep := Deposit(principal: money({dec(inp["principal"])}, "EUR"), annual_rate_pct: {dec(inp["rate"])}, '
            f'break_rate_pct: {dec(inp["break_rate"])}, start_date: "{inp["start"]}", maturity: "{inp["maturity"]}", '
            f'convention: "{inp["conv"]}", paid_back_on: "{inp["back"]}")\n'
            f'    match payout(dep, money({dec(inp["exemption"])}, "EUR")) {{\n'
            "        Ok(value) {\n"
            "            echo(amount(value.interest))\n"
            "            echo(amount(value.exemption_used))\n"
            "            echo(amount(value.tax))\n"
            "            echo(amount(value.surcharge))\n"
            "            echo(amount(value.paid_out))\n"
            "        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    return (f'p = S.payout(S.Deposit(Decimal("{inp["principal"]}"), Decimal("{inp["rate"]}"), Decimal("{inp["break_rate"]}"), '
            f'"{inp["start"]}", "{inp["maturity"]}", "{inp["conv"]}", "{inp["back"]}"), Decimal("{inp["exemption"]}")); '
            'r = [p.interest, p.exemption_used, p.tax, p.surcharge, p.paid_out]')
