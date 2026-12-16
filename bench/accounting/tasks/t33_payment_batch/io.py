"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line per payment with its decision, then `released_count released_total`, then `held_count held_total`.
A payment row is [iban, amount, reference]."""


def sfr_body(inp, dec):
    pays = ", ".join(f'Payment(iban: "{i}", amount: money({dec(a)}, "EUR"), reference: "{ref}")' for i, a, ref in inp["payments"])
    return (f"    payments: [Payment] := [{pays}]\n"
            f'    r := check_batch(payments, money({dec(inp["payment_limit"])}, "EUR"), money({dec(inp["daily_limit"])}, "EUR"), '
            f'money({dec(inp["released_today"])}, "EUR"))\n'
            "    for d in &r.decisions {\n"
            "        echo(d)\n"
            "    }\n"
            '    echo("{r.released_count} {amount(r.released_total)}")\n'
            '    echo("{r.held_count} {amount(r.held_total)}")\n')


def py_call(inp):
    pays = ", ".join(f'S.Payment("{i}", Decimal("{a}"), "{ref}")' for i, a, ref in inp["payments"])
    return (f'v = S.check_batch([{pays}], Decimal("{inp["payment_limit"]}"), Decimal("{inp["daily_limit"]}"), '
            f'Decimal("{inp["released_today"]}")); '
            'r = list(v.decisions) + [f"{v.released_count} {v.released_total}", f"{v.held_count} {v.held_total}"]')
