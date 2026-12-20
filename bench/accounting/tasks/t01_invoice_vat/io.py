"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`."""


def sfr_body(inp, dec):
    cur = inp["currency"]
    lines = ", ".join(
        f'Line(qty: {q}, unit_price: money({dec(p)}, "{cur}"), discount_pct: {dec(d)}, vat_rate: {r})'
        for q, p, d, r in inp["lines"])
    return (f"    lines: [Line] := [{lines}]\n"
            f'    r := invoice_totals(lines, "{cur}")\n'
            "    echo(amount(r.net))\n    echo(amount(r.vat))\n    echo(amount(r.gross))\n")


def py_call(inp):
    lines = ", ".join(f'S.Line({q}, Decimal("{p}"), Decimal("{d}"), {r})' for q, p, d, r in inp["lines"])
    return f'r = S.invoice_totals([{lines}], "{inp["currency"]}")'
