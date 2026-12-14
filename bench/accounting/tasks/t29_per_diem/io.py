"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: the allowance for each day of the trip, then the total."""


def sfr_body(inp, dec):
    meals = ", ".join(f'Meal(date: "{d}", kind: "{k}")' for d, k in inp["meals"])
    return (f"    meals: [Meal] := [{meals}]\n"
            f'    a := per_diem("{inp["departure"]}", "{inp["back_home"]}", money({dec(inp["full_day"])}, "EUR"), '
            f'money({dec(inp["reduced"])}, "EUR"), meals)\n'
            "    for d in &a.days {\n        echo(amount(d))\n    }\n"
            "    echo(amount(a.total))\n")


def py_call(inp):
    meals = ", ".join(f'S.Meal("{d}", "{k}")' for d, k in inp["meals"])
    return (f'a = S.per_diem("{inp["departure"]}", "{inp["back_home"]}", Decimal("{inp["full_day"]}"), '
            f'Decimal("{inp["reduced"]}"), [{meals}]); r = list(a.days) + [a.total]')
