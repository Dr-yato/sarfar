"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output: one line `seller voucher_share commission fee_share payout` per seller, then the payment fee,
then the platform's net."""


def sfr_body(inp, dec):
    items = ", ".join(f'Item(seller_id: {s}, quantity: {q}, unit_price: money({dec(p)}, "EUR"))'
                      for s, q, p in inp["items"])
    return (f"    items: [Item] := [{items}]\n"
            f'    r := settle_order(items, money({dec(inp["voucher"])}, "EUR"))\n'
            "    for l in &r.sellers {\n"
            '        echo("{l.seller_id} {amount(l.voucher_share)} {amount(l.commission)} {amount(l.fee_share)} {amount(l.payout)}")\n'
            "    }\n"
            "    echo(amount(r.payment_fee))\n"
            "    echo(amount(r.platform_net))\n")


def py_call(inp):
    items = ", ".join(f'S.Item({s}, {q}, Decimal("{p}"))' for s, q, p in inp["items"])
    return (f'x = S.settle_order([{items}], Decimal("{inp["voucher"]}")); '
            'r = [f"{l.seller_id} {l.voucher_share} {l.commission} {l.fee_share} {l.payout}" for l in x.sellers]'
            ' + [x.payment_fee, x.platform_net]')
