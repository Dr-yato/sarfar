"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `reference amount balance` per statement entry, then the booked balance, the value-dated
balance, the open card holds and the available balance, one per line."""

CLOSING = ["booked_balance", "value_dated_balance", "open_holds", "available"]


def sfr_body(inp, dec):
    ents = ", ".join(f'Entry(reference: "{r}", booking_date: "{b}", value_date: "{v}", amount: money({dec(a)}, "EUR"))'
                     for r, b, v, a in inp["entries"])
    hs = ", ".join(f'CardHold(reference: "{r}", authorised: "{d}", amount: money({dec(a)}, "EUR"), settled: "{s}")'
                   for r, d, a, s in inp["holds"])
    out = "".join(f"    echo(amount(st.{x}))\n" for x in CLOSING)
    return (f"    entries: [Entry] := [{ents}]\n"
            f"    holds: [CardHold] := [{hs}]\n"
            f'    st := account_statement(money({dec(inp["opening"])}, "EUR"), "{inp["start"]}", "{inp["end"]}", '
            f'money({dec(inp["overdraft"])}, "EUR"), entries, holds)\n'
            "    for l in &st.lines {\n"
            '        echo("{l.reference} {amount(l.amount)} {amount(l.balance)}")\n'
            "    }\n" + out)


def py_call(inp):
    ents = ", ".join(f'S.Entry("{r}", "{b}", "{v}", Decimal("{a}"))' for r, b, v, a in inp["entries"])
    hs = ", ".join(f'S.CardHold("{r}", "{d}", Decimal("{a}"), "{s}")' for r, d, a, s in inp["holds"])
    closing = ", ".join(f"st.{x}" for x in CLOSING)
    return (f'st = S.account_statement(Decimal("{inp["opening"]}"), "{inp["start"]}", "{inp["end"]}", '
            f'Decimal("{inp["overdraft"]}"), [{ents}], [{hs}]); '
            f'r = [f"{{l.reference}} {{l.amount}} {{l.balance}}" for l in st.lines] + [{closing}]')
