"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `status approved` per invoice line, then `decision approved`."""


def sfr_body(inp, dec):
    po = ", ".join(f'PoLine(line_no: {n}, price: money({dec(p)}, "EUR"), received: {r}, invoiced: {i})'
                   for n, p, r, i in inp["po"])
    inv = ", ".join(f'InvoiceLine(po_line: {n}, quantity: {q}, price: money({dec(p)}, "EUR"))'
                    for n, q, p in inp["invoice"])
    return (f"    po_lines: [PoLine] := [{po}]\n"
            f"    invoice_lines: [InvoiceLine] := [{inv}]\n"
            f'    r := match_invoice(po_lines, invoice_lines, {dec(inp["pct"])}, money({dec(inp["abs"])}, "EUR"))\n'
            "    for l in &r.lines {\n"
            '        echo("{l.status} {amount(l.approved)}")\n'
            "    }\n"
            '    echo("{r.decision} {amount(r.approved)}")\n')


def py_call(inp):
    po = ", ".join(f'S.PoLine({n}, Decimal("{p}"), {r}, {i})' for n, p, r, i in inp["po"])
    inv = ", ".join(f'S.InvoiceLine({n}, {q}, Decimal("{p}"))' for n, q, p in inp["invoice"])
    return (f'm = S.match_invoice([{po}], [{inv}], Decimal("{inp["pct"]}"), Decimal("{inp["abs"]}")); '
            'r = [f"{l.status} {l.approved}" for l in m.lines] + [f"{m.decision} {m.approved}"]')
