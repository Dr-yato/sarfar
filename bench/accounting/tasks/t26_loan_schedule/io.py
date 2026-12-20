"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `month paid interest repayment balance` per month, then the total interest, or ERROR.
An extra repayment row is [month, amount]."""


def sfr_body(inp, dec):
    extras = ", ".join(f'ExtraRepayment(month: {m}, amount: money({dec(a)}, "EUR"))' for m, a in inp["extras"])
    return (f"    extras: [ExtraRepayment] := [{extras}]\n"
            f'    match loan_schedule(money({dec(inp["principal"])}, "EUR"), {dec(inp["rate"])}, money({dec(inp["instalment"])}, "EUR"), extras) {{\n'
            "        Ok(value) {\n            for l in &value.lines {\n"
            '                echo("{l.month} {amount(l.paid)} {amount(l.interest)} {amount(l.repayment)} {amount(l.balance)}")\n            }\n'
            "            echo(amount(value.total_interest))\n        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    extras = ", ".join(f'S.ExtraRepayment({m}, Decimal("{a}"))' for m, a in inp["extras"])
    return (f'v = S.loan_schedule(Decimal("{inp["principal"]}"), Decimal("{inp["rate"]}"), Decimal("{inp["instalment"]}"), [{extras}]); '
            'r = [f"{l.month} {l.paid} {l.interest} {l.repayment} {l.balance}" for l in v.lines] + [v.total_interest]')
