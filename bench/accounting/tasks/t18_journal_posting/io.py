"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `account side amount` per account with a balance, or ERROR."""


def sfr_body(inp, dec):
    entries = []
    for cur, rate, lines in inp["entries"]:
        ls = ", ".join(f'Line(account: {a}, side: "{s}", amount: money({dec(x)}, "{cur}"))' for a, s, x in lines)
        entries.append(f"Entry(rate: {dec(rate)}, lines: [{ls}])")
    return (f"    entries: [Entry] := [{', '.join(entries)}]\n"
            f'    match post_batch(entries, {inp["rounding_account"]}) {{\n'
            "        Ok(value) {\n            for b in &value {\n"
            '                echo("{b.account} {b.side} {amount(b.amount)}")\n            }\n        }\n'
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    entries = []
    for cur, rate, lines in inp["entries"]:
        ls = ", ".join(f'S.Line({a}, "{s}", Decimal("{x}"))' for a, s, x in lines)
        entries.append(f'S.Entry("{cur}", Decimal("{rate}"), [{ls}])')
    return (f'bs = S.post_batch([{", ".join(entries)}], {inp["rounding_account"]}); '
            'r = [f"{b.account} {b.side} {b.amount}" for b in bs]')
