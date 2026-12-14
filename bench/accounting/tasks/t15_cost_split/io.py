"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `code net vat cost` per cost centre, then the recoverable VAT; or ERROR.
A key row is [code, percent, vat_exempt]."""


def sfr_body(inp, dec):
    key = ", ".join(f'CostShare(code: "{c}", percent: {dec(p)}, vat_exempt: {"true" if x else "false"})'
                    for c, p, x in inp["key"])
    return (f"    key: [CostShare] := [{key}]\n"
            f'    match split_invoice(money({dec(inp["net"])}, "EUR"), money({dec(inp["vat"])}, "EUR"), key) {{\n'
            "        Ok(value) {\n            for b in &value.bookings {\n"
            '                echo("{b.code} {amount(b.net)} {amount(b.vat)} {amount(b.cost)}")\n            }\n'
            "            echo(amount(value.recoverable_vat))\n        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    key = ", ".join(f'S.CostShare("{c}", Decimal("{p}"), {x})' for c, p, x in inp["key"])
    return (f'v = S.split_invoice(Decimal("{inp["net"]}"), Decimal("{inp["vat"]}"), [{key}]); '
            'r = [f"{b.code} {b.net} {b.vat} {b.cost}" for b in v.bookings] + [v.recoverable_vat]')
