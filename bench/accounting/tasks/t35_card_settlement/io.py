"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: the fee of each transaction, then sales, refunds, chargebacks, total fees, payout, carried forward."""

TOTALS = ["sales", "refunds", "chargebacks", "total_fees", "payout", "carried_forward"]


def sfr_body(inp, dec):
    p, f, mn, cb = inp["contract"]
    txs = ", ".join(f'Transaction(reference: "{ref}", kind: "{k}", amount: money({dec(a)}, "EUR"))'
                    for ref, k, a in inp["transactions"])
    out = "".join(f"    echo(amount(s.{x}))\n" for x in TOTALS)
    return (f'    contract := Contract(percent: {dec(p)}, fixed: money({dec(f)}, "EUR"), minimum: money({dec(mn)}, "EUR"), '
            f'chargeback_fee: money({dec(cb)}, "EUR"))\n'
            f"    transactions: [Transaction] := [{txs}]\n"
            f'    s := settle_day(contract, transactions, money({dec(inp["carried"])}, "EUR"))\n'
            "    for x in &s.fees {\n        echo(amount(x))\n    }\n" + out)


def py_call(inp):
    p, f, mn, cb = inp["contract"]
    txs = ", ".join(f'S.Transaction("{ref}", "{k}", Decimal("{a}"))' for ref, k, a in inp["transactions"])
    totals = ", ".join(f"s.{x}" for x in TOTALS)
    return (f'c = S.Contract(Decimal("{p}"), Decimal("{f}"), Decimal("{mn}"), Decimal("{cb}")); '
            f's = S.settle_day(c, [{txs}], Decimal("{inp["carried"]}")); r = list(s.fees) + [{totals}]')
