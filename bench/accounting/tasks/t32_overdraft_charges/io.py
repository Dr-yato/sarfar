"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: `days_overdrawn days_over_limit`, interest_within, interest_over, fees, total.
A balance row is [date, closing balance]; terms is [limit, rate_within_pct, rate_over_pct, fee_per_day, fee_cap_month]."""


def sfr_body(inp, dec):
    rows = ", ".join(f'DayBalance(date: "{d}", balance: money({dec(b)}, "EUR"))' for d, b in inp["balances"])
    lim, rw, ro, fee, cap = inp["terms"]
    return (f"    balances: [DayBalance] := [{rows}]\n"
            f'    terms := Terms(limit: money({dec(lim)}, "EUR"), rate_within_pct: {dec(rw)}, rate_over_pct: {dec(ro)}, '
            f'fee_per_day: money({dec(fee)}, "EUR"), fee_cap_month: money({dec(cap)}, "EUR"))\n'
            f'    r := overdraft_charges(money({dec(inp["opening"])}, "EUR"), "{inp["start"]}", "{inp["end"]}", balances, terms)\n'
            '    echo("{r.days_overdrawn} {r.days_over_limit}")\n'
            "    echo(amount(r.interest_within))\n"
            "    echo(amount(r.interest_over))\n"
            "    echo(amount(r.fees))\n"
            "    echo(amount(r.total))\n")


def py_call(inp):
    rows = ", ".join(f'S.DayBalance("{d}", Decimal("{b}"))' for d, b in inp["balances"])
    lim, rw, ro, fee, cap = inp["terms"]
    terms = f'S.Terms(Decimal("{lim}"), Decimal("{rw}"), Decimal("{ro}"), Decimal("{fee}"), Decimal("{cap}"))'
    return (f'v = S.overdraft_charges(Decimal("{inp["opening"]}"), "{inp["start"]}", "{inp["end"]}", [{rows}], {terms}); '
            'r = [f"{v.days_overdrawn} {v.days_over_limit}", v.interest_within, v.interest_over, v.fees, v.total]')
