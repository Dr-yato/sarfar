"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`."""


def sfr_body(inp, dec):
    ws = ", ".join(str(w) for w in inp["weights"])
    return (f"    ws: [int] := [{ws}]\n"
            f'    match allocate_payment(money({dec(inp["total"])}, "EUR"), ws) {{\n'
            "        Ok(value) {\n            for m in &value {\n                echo(amount(m))\n            }\n        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    return f'r = S.allocate_payment(Decimal("{inp["total"]}"), {inp["weights"]!r})'
