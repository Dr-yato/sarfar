"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`."""


def sfr_body(inp, dec):
    rates = ", ".join(f'"{k}": {dec(v)}' for k, v in inp["rates"].items())
    return (f"    rates: Map[string, decimal] := {{{rates}}}\n"
            f'    match approvers(money({dec(inp["amount"])}, "{inp["currency"]}"), rates) {{\n'
            "        Ok(value) {\n            for s in &value {\n                echo(s)\n            }\n        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    rates = ", ".join(f'"{k}": Decimal("{v}")' for k, v in inp["rates"].items())
    return f'r = S.approvers(Decimal("{inp["amount"]}"), "{inp["currency"]}", {{{rates}}})'
