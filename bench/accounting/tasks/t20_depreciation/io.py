"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `year depreciation book_value` per year."""


def sfr_body(inp, dec):
    return (f'    r := depreciation_schedule(money({dec(inp["cost"])}, "EUR"), money({dec(inp["residual"])}, "EUR"), '
            f'{inp["life"]}, {inp["year"]}, {inp["month"]})\n'
            "    for y in &r {\n"
            '        echo("{y.year} {amount(y.depreciation)} {amount(y.book_value)}")\n'
            "    }\n")


def py_call(inp):
    return (f'r = [f"{{y.year}} {{y.depreciation}} {{y.book_value}}" for y in S.depreciation_schedule('
            f'Decimal("{inp["cost"]}"), Decimal("{inp["residual"]}"), {inp["life"]}, {inp["year"]}, {inp["month"]})]')
