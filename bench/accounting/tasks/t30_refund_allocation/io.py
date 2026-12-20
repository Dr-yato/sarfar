"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: `method amount` for each payment, then `19 gross vat`, then `7 gross vat`; or ERROR."""


def sfr_body(inp, dec):
    lines = ", ".join(f'OrderLine(unit_price: money({dec(p)}, "EUR"), quantity: {q}, vat_rate: {v}, returned_before: {b}, returned_now: {n})'
                      for p, q, v, b, n in inp["lines"])
    pays = ", ".join(f'Payment(method: "{m}", paid: money({dec(a)}, "EUR"), refunded_before: money({dec(b)}, "EUR"))'
                     for m, a, b in inp["payments"])
    return (f"    order_lines: [OrderLine] := [{lines}]\n"
            f"    pays: [Payment] := [{pays}]\n"
            f'    match refund_return(order_lines, money({dec(inp["shipping"])}, "EUR"), clone(pays)) {{\n'
            "        Ok(value) {\n"
            "            for i, p in &pays {\n"
            '                echo("{p.method} {amount(value.to_payments[i])}")\n'
            "            }\n"
            '            echo("19 {amount(value.gross_19)} {amount(value.vat_19)}")\n'
            '            echo("7 {amount(value.gross_7)} {amount(value.vat_7)}")\n'
            "        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    lines = ", ".join(f'S.OrderLine(Decimal("{p}"), {q}, {v}, {b}, {n})' for p, q, v, b, n in inp["lines"])
    pays = ", ".join(f'S.Payment("{m}", Decimal("{a}"), Decimal("{b}"))' for m, a, b in inp["payments"])
    methods = [m for m, _, _ in inp["payments"]]
    return (f'f = S.refund_return([{lines}], Decimal("{inp["shipping"]}"), [{pays}]); '
            f'r = [f"{{m}} {{x}}" for m, x in zip({methods!r}, f.to_payments)] + '
            '[f"19 {f.gross_19} {f.vat_19}", f"7 {f.gross_7} {f.vat_7}"]')
