"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: net, vat, gross, deposits_net, deposits_vat, remaining_net, remaining_vat, received,
amount_due; or ERROR."""

FIELDS = ["net", "vat", "gross", "deposits_net", "deposits_vat", "remaining_net", "remaining_vat", "received", "amount_due"]


def sfr_body(inp, dec):
    deps = ", ".join(f'Deposit(net: money({dec(n)}, "EUR"), vat: money({dec(v)}, "EUR"), paid: money({dec(p)}, "EUR"))'
                     for n, v, p in inp["deposits"])
    out = "".join(f"            echo(amount(value.{f}))\n" for f in FIELDS)
    return (f"    deposits: [Deposit] := [{deps}]\n"
            f'    match final_invoice(money({dec(inp["contract_net"])}, "EUR"), {dec(inp["vat_pct"])}, deposits) {{\n'
            "        Ok(value) {\n" + out + "        }\n"
            '        Err(error) {\n            echo("ERROR")\n        }\n    }\n')


def py_call(inp):
    deps = ", ".join(f'S.Deposit(Decimal("{n}"), Decimal("{v}"), Decimal("{p}"))' for n, v, p in inp["deposits"])
    fields = ", ".join(f"v.{f}" for f in FIELDS)
    return (f'v = S.final_invoice(Decimal("{inp["contract_net"]}"), Decimal("{inp["vat_pct"]}"), [{deps}]); '
            f"r = [{fields}]")
