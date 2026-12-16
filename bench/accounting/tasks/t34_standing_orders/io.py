"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `date order_id amount status` per execution, then the total executed, the total skipped and the
closing balance, one per line. An order row is [order_id, amount, frequency, first_date, last_date]; a credit row is [date, amount]."""


def sfr_body(inp, dec):
    orders = ", ".join(f'StandingOrder(order_id: {i}, amount: money({dec(a)}, "EUR"), frequency: "{f}", first_date: "{d1}", last_date: "{d2}")'
                       for i, a, f, d1, d2 in inp["orders"])
    credits = ", ".join(f'Credit(date: "{d}", amount: money({dec(a)}, "EUR"))' for d, a in inp["credits"])
    return (f"    orders: [StandingOrder] := [{orders}]\n"
            f"    credits: [Credit] := [{credits}]\n"
            f'    r := forecast_orders(money({dec(inp["opening"])}, "EUR"), "{inp["start"]}", "{inp["end"]}", orders, credits)\n'
            "    for e in &r.executions {\n"
            '        echo("{e.date} {e.order_id} {amount(e.amount)} {e.status}")\n'
            "    }\n"
            "    echo(amount(r.total_executed))\n"
            "    echo(amount(r.total_skipped))\n"
            "    echo(amount(r.closing_balance))\n")


def py_call(inp):
    orders = ", ".join(f'S.StandingOrder({i}, Decimal("{a}"), "{f}", "{d1}", "{d2}")' for i, a, f, d1, d2 in inp["orders"])
    credits = ", ".join(f'S.Credit("{d}", Decimal("{a}"))' for d, a in inp["credits"])
    return (f'v = S.forecast_orders(Decimal("{inp["opening"]}"), "{inp["start"]}", "{inp["end"]}", [{orders}], [{credits}]); '
            'r = [f"{e.date} {e.order_id} {e.amount} {e.status}" for e in v.executions] + [v.total_executed, v.total_skipped, v.closing_balance]')
