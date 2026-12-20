"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `eur_received cleared_eur difference` per payment, then one line `open_amount open_eur`, or ERROR."""


def sfr_body(inp, dec):
    cur = inp["currency"]
    pays = ", ".join(f'Payment(amount: money({dec(a)}, "{cur}"), rate: {dec(r)})' for a, r in inp["payments"])
    return (f'    invoice := Invoice(amount: money({dec(inp["amount"])}, "{cur}"), booked_eur: money({dec(inp["booked_eur"])}, "EUR"))\n'
            f"    payments: [Payment] := [{pays}]\n"
            "    match settle(invoice, payments) {\n"
            "        Ok(value) {\n            for l in &value.lines {\n"
            '                echo("{amount(l.eur_received)} {amount(l.cleared_eur)} {amount(l.difference)}")\n            }\n'
            '            echo("{amount(value.open_amount)} {amount(value.open_eur)}")\n        }\n'
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    pays = ", ".join(f'S.Payment(Decimal("{a}"), Decimal("{r}"))' for a, r in inp["payments"])
    return (f'v = S.settle(S.Invoice(Decimal("{inp["amount"]}"), "{inp["currency"]}", Decimal("{inp["booked_eur"]}")), [{pays}]); '
            'r = [f"{l.eur_received} {l.cleared_eur} {l.difference}" for l in v.lines] + [f"{v.open_amount} {v.open_eur}"]')
