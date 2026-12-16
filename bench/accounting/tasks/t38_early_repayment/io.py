"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: interest, compensation, total; or ERROR."""


def sfr_body(inp, dec):
    return (f'    req := PayoffRequest(balance: money({dec(inp["balance"])}, "EUR"), annual_rate_pct: {dec(inp["rate"])}, '
            f'last_instalment: "{inp["last"]}", repayment_day: "{inp["pay"]}", term_end: "{inp["end"]}", '
            f'free_amount_left: money({dec(inp["free"])}, "EUR"))\n'
            "    match payoff_quote(req) {\n"
            "        Ok(value) {\n"
            "            echo(amount(value.interest))\n"
            "            echo(amount(value.compensation))\n"
            "            echo(amount(value.total))\n"
            "        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    return (f'q = S.payoff_quote(S.PayoffRequest(Decimal("{inp["balance"]}"), Decimal("{inp["rate"]}"), "{inp["last"]}", '
            f'"{inp["pay"]}", "{inp["end"]}", Decimal("{inp["free"]}"))); r = [q.interest, q.compensation, q.total]')
