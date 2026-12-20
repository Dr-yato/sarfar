"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: the credit for each invoice line, then net_19, vat_19, net_7, vat_7, gross; or ERROR."""


def _ints(xs):
    return "[" + ", ".join(str(x) for x in xs) + "]"


def sfr_body(inp, dec):
    lines = ", ".join(f'InvoiceLine(quantity: {q}, unit_price: money({dec(p)}, "EUR"), vat_rate: {v})'
                      for q, p, v in inp["lines"])
    earlier = ", ".join(_ints(n) for n in inp["earlier"])
    return (f"    inv_lines: [InvoiceLine] := [{lines}]\n"
            f"    earlier: [[int]] := [{earlier}]\n"
            f"    now: [int] := {_ints(inp['returned'])}\n"
            f"    match credit_note(inv_lines, {dec(inp['discount'])}, earlier, now) {{\n"
            "        Ok(value) {\n"
            "            for c in &value.line_credits {\n                echo(amount(c))\n            }\n"
            "            echo(amount(value.net_19))\n            echo(amount(value.vat_19))\n"
            "            echo(amount(value.net_7))\n            echo(amount(value.vat_7))\n"
            "            echo(amount(value.gross))\n"
            "        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    lines = ", ".join(f'S.InvoiceLine({q}, Decimal("{p}"), {v})' for q, p, v in inp["lines"])
    return (f'c = S.credit_note([{lines}], Decimal("{inp["discount"]}"), {inp["earlier"]!r}, {inp["returned"]!r}); '
            "r = c.line_credits + [c.net_19, c.vat_19, c.net_7, c.vat_7, c.gross]")
