"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: net_sales, commission, clawback, payout, carried_forward.
A return row is [amount, sold_in]."""

FIELDS = ["net_sales", "commission", "clawback", "payout", "carried_forward"]


def sfr_body(inp, dec):
    sales = ", ".join(f'money({dec(a)}, "EUR")' for a in inp["sales"])
    rets = ", ".join(f'SalesReturn(amount: money({dec(a)}, "EUR"), sold_in: "{q}")' for a, q in inp["returns"])
    earlier = ", ".join(f'"{q}": money({dec(a)}, "EUR")' for q, a in inp["earlier_sales"].items())
    out = "".join(f"    echo(amount(r.{f}))\n" for f in FIELDS)
    return (f"    sales: [money] := [{sales}]\n"
            f"    returns: [SalesReturn] := [{rets}]\n"
            f"    earlier_sales: Map[string, money] := {{{earlier}}}\n"
            f'    r := commission_statement("{inp["quarter"]}", sales, returns, earlier_sales, money({dec(inp["brought_forward"])}, "EUR"))\n'
            + out)


def py_call(inp):
    sales = ", ".join(f'Decimal("{a}")' for a in inp["sales"])
    rets = ", ".join(f'S.SalesReturn(Decimal("{a}"), "{q}")' for a, q in inp["returns"])
    earlier = ", ".join(f'"{q}": Decimal("{a}")' for q, a in inp["earlier_sales"].items())
    fields = ", ".join(f"v.{f}" for f in FIELDS)
    return (f'v = S.commission_statement("{inp["quarter"]}", [{sales}], [{rets}], {{{earlier}}}, Decimal("{inp["brought_forward"]}")); '
            f"r = [{fields}]")
