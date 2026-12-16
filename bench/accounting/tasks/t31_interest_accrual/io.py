"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: the interest days, the interest and the closing balance, one per line, or ERROR.
A movement row is [value_date, amount]; a rate row is [valid_from, rate_pct]."""


def sfr_body(inp, dec):
    moves = ", ".join(f'Movement(value_date: "{d}", amount: money({dec(a)}, "EUR"))' for d, a in inp["movements"])
    rates = ", ".join(f'RateChange(valid_from: "{d}", rate_pct: {dec(p)})' for d, p in inp["rates"])
    return (f"    movements: [Movement] := [{moves}]\n"
            f"    rates: [RateChange] := [{rates}]\n"
            f'    match period_interest(money({dec(inp["opening"])}, "EUR"), "{inp["start"]}", "{inp["end"]}", movements, rates, "{inp["convention"]}") {{\n'
            "        Ok(value) {\n"
            "            echo(value.interest_days)\n"
            "            echo(amount(value.interest))\n"
            "            echo(amount(value.closing_balance))\n"
            "        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    moves = ", ".join(f'S.Movement("{d}", Decimal("{a}"))' for d, a in inp["movements"])
    rates = ", ".join(f'S.RateChange("{d}", Decimal("{p}"))' for d, p in inp["rates"])
    return (f'v = S.period_interest(Decimal("{inp["opening"]}"), "{inp["start"]}", "{inp["end"]}", [{moves}], [{rates}], "{inp["convention"]}"); '
            "r = [v.interest_days, v.interest, v.closing_balance]")
