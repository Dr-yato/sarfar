"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `due_date amount` per payment, or ERROR."""


def sfr_body(inp, dec):
    return (f'    match payment_plan(money({dec(inp["total"])}, "EUR"), "{inp["start"]}", {inp["n"]}, {dec(inp["down_pct"])}) {{\n'
            "        Ok(value) {\n"
            "            for p in &value {\n"
            '                echo("{p.due_date} {amount(p.amount)}")\n'
            "            }\n"
            "        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    return (f'r = [f"{{p.due_date}} {{p.amount}}" for p in S.payment_plan(Decimal("{inp["total"]}"), '
            f'"{inp["start"]}", {inp["n"]}, Decimal("{inp["down_pct"]}"))]')
