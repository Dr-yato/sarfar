"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: the cost of each sale, then the cost of sales, then `closing_quantity closing_value`; or ERROR."""


def sfr_body(inp, dec):
    mvs = ", ".join(f'Movement(kind: "{k}", reference: "{ref}", quantity: {q}, invoice_amount: money({dec(a)}, "EUR"))'
                    for k, ref, q, a in inp["movements"])
    return (f"    mvs: [Movement] := [{mvs}]\n"
            "    match fifo_month(mvs) {\n"
            "        Ok(value) {\n"
            "            for c in &value.sale_costs {\n                echo(amount(c))\n            }\n"
            "            echo(amount(value.cost_of_sales))\n"
            '            echo("{value.closing_quantity} {amount(value.closing_value)}")\n'
            "        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    mvs = ", ".join(f'S.Movement("{k}", "{ref}", {q}, Decimal("{a}"))' for k, ref, q, a in inp["movements"])
    return (f"f = S.fifo_month([{mvs}]); "
            'r = list(f.sale_costs) + [f.cost_of_sales, f"{f.closing_quantity} {f.closing_value}"]')
