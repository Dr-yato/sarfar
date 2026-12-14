"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: net_19, vat_19, net_7, vat_7, total, to_pay."""

FIELDS = ["net_19", "vat_19", "net_7", "vat_7", "total", "to_pay"]


def sfr_body(inp, dec):
    items = ", ".join(f'CartItem(quantity: {q}, unit_price: money({dec(p)}, "EUR"), vat_rate: {v})' for q, p, v in inp["items"])
    eur = lambda k: f'money({dec(inp[k])}, "EUR")'
    out = "".join(f"    echo(amount(r.{f}))\n" for f in FIELDS)
    return (f"    items: [CartItem] := [{items}]\n"
            f'    r := checkout(items, {dec(inp["coupon_pct"])}, {eur("voucher")}, {eur("shipping_fee")}, {eur("gift_card")})\n' + out)


def py_call(inp):
    items = ", ".join(f'S.CartItem({q}, Decimal("{p}"), {v})' for q, p, v in inp["items"])
    d = lambda k: f'Decimal("{inp[k]}")'
    fields = ", ".join(f"v.{f}" for f in FIELDS)
    return (f'v = S.checkout([{items}], {d("coupon_pct")}, {d("voucher")}, {d("shipping_fee")}, {d("gift_card")}); '
            f"r = [{fields}]")
