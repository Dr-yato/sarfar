from decimal import Decimal


def co(items, coupon="0", voucher="0.00", fee="4.95", card="0.00"):
    return {"items": items, "coupon_pct": coupon, "voucher": voucher, "shipping_fee": fee, "gift_card": card}


def call(m, inp):
    v = m.checkout([m.CartItem(q, Decimal(p), r) for q, p, r in inp["items"]], Decimal(inp["coupon_pct"]),
                   Decimal(inp["voucher"]), Decimal(inp["shipping_fee"]), Decimal(inp["gift_card"]))
    return [str(x) for x in (v.net_19, v.vat_19, v.net_7, v.vat_7, v.total, v.to_pay)]


ROWS = [
 ("public example 1", [], co([[2, "12.90", 19], [1, "9.99", 7]], coupon="10")),
 ("public example 2", [], co([[1, "59.00", 19], [2, "7.49", 7]], voucher="10.00")),
 ("a gift card leaves the invoice and VAT unchanged and only lowers the amount to pay (not a 25.00 discount)",
  ["R9", "R10"], co([[1, "89.00", 19], [1, "24.00", 7]], card="25.00")),
 ("a gift card larger than the invoice: nothing left to pay, the rest stays on the card",
  ["R10"], co([[1, "19.90", 19]], card="50.00")),
 ("VAT per rate on the totals: 3 x 1.99 plus shipping gives 1.74 (per line 1.75)",
  ["R1", "R2", "R7"], co([[1, "1.99", 19], [1, "1.99", 19], [1, "1.99", 19]])),
 ("VAT is extracted from gross (x 7/107), not added on top (x 7%)",
  ["R1"], co([[4, "13.75", 7]], fee="0.00")),
 ("the coupon does not reduce shipping",
  ["R3", "R7"], co([[1, "30.00", 19], [1, "10.00", 7]], coupon="20")),
 ("coupon 10% of 12.25 = 1.225 rounds up to 1.23 (half-even gives 1.22); boundary on commercial rounding",
  ["R3"], co([[1, "12.25", 19]], coupon="10", fee="0.00")),
 ("coupon on the goods total at each rate: 10% of 2 x 1.14 = 0.23 (per item 0.22)",
  ["R3"], co([[1, "1.14", 19], [1, "1.14", 19]], coupon="10", fee="0.00")),
 ("coupon first, then voucher: 100.00 - 10% - 10.00 = 80.00 (voucher first gives 81.00)",
  ["R4", "R5"], co([[1, "100.00", 19]], coupon="10", voucher="10.00")),
 ("voucher share at 7% is exactly half a cent: 0.025 rounds to 0.03 and 19% gets the rest 0.02; boundary on rounding",
  ["R5", "R6"], co([[1, "30.00", 19], [1, "30.00", 7]], voucher="0.05")),
 ("voucher split by the goods after the coupon: 7% share 10.00 x 4.99 / 36.04 = 1.38 (before the coupon 1.39)",
  ["R4", "R6"], co([[1, "34.50", 19], [1, "5.55", 7]], coupon="10", voucher="10.00")),
 ("voucher on 7% goods only lowers the 7% VAT; shipping stays at 19%",
  ["R5", "R7"], co([[3, "8.99", 7]], voucher="5.00")),
 ("voucher larger than the goods: goods go to zero, shipping is still charged, the rest of the voucher is lost",
  ["R5", "R6", "R8"], co([[1, "12.00", 19], [1, "6.00", 7]], voucher="25.00")),
 ("goods of exactly 50.00 after the coupon ship free",
  ["R8"], co([[1, "62.50", 19]], coupon="20")),
 ("goods of 52.00 before but 46.80 after the coupon: shipping is charged",
  ["R8", "R3"], co([[2, "26.00", 19]], coupon="10")),
 ("the voucher can push the goods under the free-shipping limit",
  ["R8", "R5", "R6"], co([[1, "40.00", 19], [1, "15.00", 7]], voucher="5.01")),
 ("full order: coupon, voucher split by goods after the coupon, free shipping and a gift card",
  ["R1", "R3", "R4", "R5", "R6", "R8", "R9", "R10"],
  co([[3, "17.95", 19], [2, "4.49", 7], [1, "129.00", 19], [5, "2.39", 7]], coupon="15", voucher="20.00", card="30.00")),
]
