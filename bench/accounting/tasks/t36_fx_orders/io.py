"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `number rate foreign eur fee` per order, then the total fees; or ERROR."""


def sfr_body(inp, dec):
    orders = ", ".join(f'Order(number: {n}, side: "{s}", currency: "{c}", given: money({dec(a)}, "{gc}"))'
                       for n, s, c, a, gc in inp["orders"])
    rates = ", ".join(f'"{k}": {dec(x)}' for k, x in inp["mids"].items())
    return (f"    orders: [Order] := [{orders}]\n"
            f"    mids: Map[string, decimal] := {{{rates}}}\n"
            "    match price_orders(orders, mids) {\n"
            "        Ok(value) {\n"
            "            for p in &value.orders {\n"
            '                echo("{p.number} {p.rate} {amount(p.foreign)} {amount(p.eur)} {amount(p.fee)}")\n'
            "            }\n"
            "            echo(amount(value.total_fees))\n"
            "        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    orders = ", ".join(f'S.Order({n}, "{s}", "{c}", Decimal("{a}"), "{gc}")' for n, s, c, a, gc in inp["orders"])
    rates = ", ".join(f'"{k}": Decimal("{x}")' for k, x in inp["mids"].items())
    return (f"b = S.price_orders([{orders}], {{{rates}}}); "
            'r = [f"{p.number} {p.rate} {p.foreign} {p.eur} {p.fee}" for p in b.orders] + [b.total_fees]')
