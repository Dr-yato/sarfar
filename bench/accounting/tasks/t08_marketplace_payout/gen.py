"""Rows for t08_marketplace_payout: (why, [rule ids], input). The first two are the public examples."""
from decimal import Decimal


def call(m, inp):
    s = m.settle_order([m.Item(a, q, Decimal(p)) for a, q, p in inp["items"]], Decimal(inp["voucher"]))
    return ([f"{l.seller_id} {l.voucher_share} {l.commission} {l.fee_share} {l.payout}" for l in s.sellers]
            + [str(s.payment_fee), str(s.platform_net)])


def order(items, voucher="0.00"):
    return {"items": items, "voucher": voucher}


ROWS = [
 ("public example 1", [], order([[1, 2, "20.00"], [2, 1, "60.00"]])),
 ("public example 2", [], order([[4, 3, "10.00"], [2, 1, "50.00"]], "8.00")),
 ("a seller with 10.00 of items pays the 2.00 minimum (15% would be 1.50)",
  ["R2"], order([[11, 1, "10.00"], [12, 1, "90.00"]])),
 ("the minimum is per seller per order, not per item: two items of 8.00 give 2.40 (per item gives 4.00)",
  ["R1", "R2"], order([[21, 1, "8.00"], [22, 1, "45.00"], [21, 1, "8.00"]])),
 ("commission half cent rounds up: 15% of 13.90 = 2.085 -> 2.09 (half-even gives 2.08)",
  ["R2", "R10"], order([[31, 1, "13.90"], [32, 2, "20.00"]])),
 ("payment fee half cent rounds up: 1.2% of 103.75 = 1.245 -> 1.25, fee 1.50",
  ["R4", "R10"], order([[41, 1, "53.75"], [42, 1, "50.00"]])),
 ("the fee is on what the customer paid after the voucher (59.82 - 10.00), and split by what was paid for each seller (by item value gives 0.35 / 0.50)",
  ["R3", "R4", "R5", "R6"], order([[51, 1, "24.28"], [52, 2, "17.77"]], "10.00")),
 ("10.00 voucher over three equal sellers: 3.34 / 3.33 / 3.33, the extra cent to the lowest seller number",
  ["R3", "R6", "R7"], order([[63, 1, "30.00"], [61, 1, "30.00"], [62, 1, "30.00"]], "10.00")),
 ("tie goes to the lower seller number even when that seller's items come later in the basket",
  ["R6", "R7", "R8"], order([[79, 2, "25.00"], [73, 1, "50.00"]], "0.05")),
 ("0.07 over 70/20/10: the two missing cents go to the largest rounding losses (sellers 81 and 83), not both to the largest seller",
  ["R3", "R6"], order([[81, 1, "70.00"], [82, 1, "20.00"], [83, 1, "10.00"]], "0.07")),
 ("one missing cent, three equal losses: the lowest seller number gets it (rounding each share and fixing the last gives seller 94 0.73)",
  ["R3", "R6"], order([[91, 1, "10.00"], [92, 1, "10.00"], [93, 1, "10.00"], [94, 1, "70.00"]], "1.03")),
 ("voucher larger than our commission: our net is negative",
  ["R3", "R9"], order([[101, 1, "15.00"], [102, 1, "12.00"]], "20.00")),
 ("one seller: it gets the whole voucher share and the whole fee",
  ["R3", "R4", "R8", "R9"], order([[5, 3, "9.99"]], "5.00")),
 ("one seller's items spread over the basket are added up before the commission",
  ["R1", "R2", "R8"], order([[7, 1, "4.99"], [3, 2, "19.95"], [7, 3, "1.25"], [3, 1, "0.10"], [7, 1, "2.50"]], "2.50")),
 ("five sellers, cents in both splits, minimum for two of them",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R9"], order([[15, 1, "33.33"], [12, 2, "6.66"], [18, 1, "101.01"], [11, 3, "2.22"], [14, 1, "47.47"]], "12.34")),
 ("large order: the parts still add up to what the customer paid",
  ["R1", "R4", "R5", "R6", "R9"], order([[300, 7, "1234.56"], [100, 3, "999.99"], [200, 1, "5.01"]], "250.00")),
 ("exactly 13.33 x 15% = 1.9995 rounds to 2.00, and 13.37 gives 2.01",
  ["R2", "R10"], order([[1, 1, "13.33"], [2, 1, "13.37"]])),
]
