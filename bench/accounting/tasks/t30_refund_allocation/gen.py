"""Input rows of t30 (the first two are the public examples) and how the reference is called.
A line is [unit_price, quantity, vat_rate, returned_before, returned_now]; a payment is [method, paid, refunded_before]."""
from decimal import Decimal


def call(m, inp):
    try:
        f = m.refund_return([m.OrderLine(Decimal(p), q, v, b, n) for p, q, v, b, n in inp["lines"]], Decimal(inp["shipping"]),
                            [m.Payment(meth, Decimal(a), Decimal(b)) for meth, a, b in inp["payments"]])
    except ValueError:
        return "ERROR"
    return ([f"{meth} {x}" for (meth, _, _), x in zip(inp["payments"], f.to_payments)]
            + [f"19 {f.gross_19} {f.vat_19}", f"7 {f.gross_7} {f.vat_7}"])


def L(price, qty, rate, before=0, now=0):
    return [price, qty, rate, before, now]


def pay(method, paid, before="0.00"):
    return [method, paid, before]


def order(lines, shipping, payments):
    return {"lines": lines, "shipping": shipping, "payments": payments}


ROWS = [
 ("public example 1", [], order([L("24.99", 2, 19, now=1), L("12.00", 1, 7)], "4.95", [pay("gift_card", "25.00"), pay("card", "41.93")])),
 ("public example 2", [], order([L("89.00", 1, 19, now=1), L("15.00", 2, 7)], "0.00", [pay("card", "50.00"), pay("gift_card", "69.00")])),
 ("the card is listed last but is refunded first",
  ["R4", "R7"], order([L("59.00", 1, 19), L("18.50", 1, 7, now=1)], "4.90",
                      [pay("store_credit", "10.00"), pay("gift_card", "20.00"), pay("card", "52.40")])),
 ("the card already got 59.90 back of its 64.70, so it takes only 4.80 and the gift card the other 25.15",
  ["R5"], order([L("29.95", 4, 19, before=2, now=1)], "4.90", [pay("gift_card", "60.00"), pay("card", "64.70", "59.90")])),
 ("card used up by an earlier return: 80.00 goes 30.00 to what is left on the gift card, then 50.00 to store credit",
  ["R2", "R4", "R5"], order([L("120.00", 1, 19, before=1), L("40.00", 2, 19, now=2)], "0.00",
                            [pay("card", "50.00", "50.00"), pay("gift_card", "100.00", "70.00"), pay("store_credit", "50.00")])),
 ("149.00 back runs through all three methods: card 40.00, gift card 100.00, store credit 9.00, shown in the order listed",
  ["R4", "R7"], order([L("149.00", 1, 19, now=1), L("29.90", 1, 7)], "4.90",
                      [pay("card", "40.00"), pay("store_credit", "43.80"), pay("gift_card", "100.00")])),
 ("this return completes the order with an earlier one, so shipping 4.90 is refunded too; VAT on 44.88 together is 7.17 (separately 7.16)",
  ["R2", "R6"], order([L("19.99", 2, 19, now=2), L("9.95", 1, 7, before=1)], "4.90", [pay("card", "54.83", "9.95")])),
 ("one unit is still with the customer, so no shipping is refunded",
  ["R2", "R6"], order([L("19.99", 2, 19, now=1), L("9.95", 1, 7, now=1)], "4.90", [pay("card", "54.83")])),
 ("books only, all sent back at once: the shipping is the only thing at 19%",
  ["R2", "R4", "R6"], order([L("14.99", 2, 7, now=2)], "3.95", [pay("gift_card", "20.00"), pay("card", "13.93")])),
 ("2 units back when 3 were ordered and 2 came back before: rejected",
  ["R3"], order([L("9.99", 3, 19, before=2, now=2), L("5.00", 1, 7, now=1)], "0.00", [pay("card", "34.97", "19.98")])),
 ("a line that came back in full before cannot take one more, even when the other line is fine",
  ["R3"], order([L("12.50", 2, 19, now=1), L("8.00", 1, 7, before=1, now=1)], "4.90", [pay("card", "37.90", "8.00")])),
 ("2 units back when 3 were ordered and 1 came back before is allowed",
  ["R2", "R3"], order([L("9.99", 3, 19, before=1, now=2), L("5.00", 1, 7)], "4.90", [pay("card", "39.87", "9.99")])),
 ("VAT per rate on the totals: 3 x 4.99 at 19% gives 2.39 (2.40 item by item), 3 x 1.49 at 7% gives 0.29 (0.30 item by item)",
  ["R6"], order([L("4.99", 3, 19, now=3), L("1.49", 3, 7, now=3), L("25.00", 1, 19)], "0.00", [pay("card", "44.44")])),
 ("no card on the order: the gift card is refunded before store credit",
  ["R4"], order([L("22.75", 2, 19, now=1)], "0.00", [pay("store_credit", "15.50"), pay("gift_card", "30.00")])),
 ("the gift card got 10.00 back before, so of 60.00 it takes 30.00 and store credit the other 30.00",
  ["R4", "R5"], order([L("30.00", 3, 19, before=1, now=2)], "0.00",
                      [pay("card", "20.00", "20.00"), pay("gift_card", "40.00", "10.00"), pay("store_credit", "30.00")])),
 ("the last return of a mixed order: both rates, shipping, an earlier card refund, payments listed out of priority order",
  ["R2", "R4", "R5", "R6", "R7"], order([L("34.95", 2, 19, before=1, now=1), L("12.99", 3, 7, before=1, now=2), L("7.49", 1, 7, now=1)], "5.90",
                                        [pay("gift_card", "50.00"), pay("store_credit", "12.26"), pay("card", "60.00", "47.94")])),
]
