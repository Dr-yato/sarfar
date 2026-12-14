"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: the amount paid, the amount not paid, the approvals joined by commas."""


def sfr_body(inp, dec):
    lines = ", ".join(
        f'ClaimLine(day: {d}, category: "{cat}", amount: money({dec(a)}, "{cur}"), quantity: {q}, has_receipt: {"true" if rc else "false"})'
        for d, cat, cur, a, q, rc in inp["lines"])
    return (f"    lines: [ClaimLine] := [{lines}]\n"
            f'    r := expense_payout(lines, {dec(inp["rate"])})\n'
            "    echo(amount(r.paid))\n"
            "    echo(amount(r.not_paid))\n"
            '    echo(join(clone(r.approvals), ","))\n')


def py_call(inp):
    lines = ", ".join(f'S.ClaimLine({d}, "{cat}", Decimal("{a}"), "{cur}", {q}, {bool(rc)})' for d, cat, cur, a, q, rc in inp["lines"])
    return (f'v = S.expense_payout([{lines}], Decimal("{inp["rate"]}")); '
            'r = [v.paid, v.not_paid, ",".join(v.approvals)]')
