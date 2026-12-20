"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: social contribution, taxable pay, income tax, net pay."""

ARGS = ["cash", "benefit", "refunds", "allowance"]


def sfr_body(inp, dec):
    args = ", ".join(f'money({dec(inp[k])}, "EUR")' for k in ARGS)
    return (f"    p := payslip({args})\n"
            "    echo(amount(p.social))\n    echo(amount(p.taxable))\n"
            "    echo(amount(p.tax))\n    echo(amount(p.net))\n")


def py_call(inp):
    args = ", ".join(f'Decimal("{inp[k]}")' for k in ARGS)
    return f"p = S.payslip({args}); r = [p.social, p.taxable, p.tax, p.net]"
