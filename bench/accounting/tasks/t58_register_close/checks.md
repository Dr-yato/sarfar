# t58_register_close: the rules on both sides (never shown to the model)

One row for each rule, in the order in which both sides check them. `parity.py` reads this table, compares it with
`sig.sfr` and `sig.py`, and runs every pair on good and bad values. The Python side raises when the condition holds.

| Rule | Declared on | SARFAR | Python: where, condition, message |
|---|---|---|---|
| C1 | Receipt | `invariant sign(tip) >= 0` | `Receipt.__post_init__`: `not self.tip >= 0`, "a tip must not be negative" |
| C2 | Receipt | `invariant sign(tip) == 0 \|\| sign(sales) > 0 && kind != PaymentKind.Voucher` | `Receipt.__post_init__`: `not (self.tip == 0 or self.sales > 0 and self.kind != PaymentKind.VOUCHER)`, "a tip needs a sale in cash or by card" |
| C3 | PaidOut | `invariant sign(amount) > 0` | `PaidOut.__post_init__`: `not self.amount > 0`, "an amount paid out must be above zero" |
| C4 | Counted | `invariant sign(cash) >= 0` | `Counted.__post_init__`: `not self.cash >= 0`, "the cash counted must not be negative" |
| C5 | the request / the result | `requires sign(opening_float) >= 0` | `check_request`: `not r.opening_float >= 0`, "the opening float must not be negative" |
| C6 | the request / the result | `requires sign(float_target) >= 0` | `check_request`: `not r.float_target >= 0`, "the target of the float must not be negative" |
| C7 | the request / the result | `requires sign(difference_limit) >= 0` | `check_request`: `not r.difference_limit >= 0`, "the limit must not be negative" |
| C8 | the request / the result | `requires distinct(map(&receipts, fn(r) { r.number }))` | `check_request`: `not distinct([x.number for x in r.receipts])`, "a receipt number is given twice" |
| C9 | the request / the result | `ensures map(&result.kinds, fn(k) { clone(k.kind) }) == [PaymentKind.Cash, PaymentKind.Card, PaymentKind.Voucher]` | `check_result`: `not [k.kind for k in kinds] == [PaymentKind.CASH, PaymentKind.CARD, PaymentKind.VOUCHER]`, "the kinds must be Cash, Card and Voucher, in this order" |
| C10 | the request / the result | `ensures map(&result.kinds, fn(k) { k.counted }) == [counted.cash, counted.card, counted.voucher]` | `check_result`: `not [k.counted for k in kinds] == [counted.cash, counted.card, counted.voucher]`, "the counted amounts must be those of the request" |
| C11 | the request / the result | `ensures all(&result.kinds, fn(k) { k.difference == k.counted - k.expected })` | `check_result`: `not all(k.difference == k.counted - k.expected for k in kinds)`, "a difference must be counted less expected" |
| C12 | the request / the result | `ensures all(&result.kinds, fn(k) { abs(k.difference) <= difference_limit })` | `check_result`: `not all(abs(k.difference) <= request.difference_limit for k in kinds)`, "no difference may be above the limit" |
| C13 | the request / the result | `ensures sign(result.surplus) >= 0 && sign(result.shortage) >= 0 && sign(result.tips) >= 0` | `check_result`: `not (result.surplus >= 0 and result.shortage >= 0 and result.tips >= 0)`, "surplus, shortage and tips must not be negative" |
| C14 | the request / the result | `ensures result.surplus - result.shortage == sum(map(&result.kinds, fn(k) { k.difference }))` | `check_result`: `not result.surplus - result.shortage == sum(k.difference for k in kinds)`, "surplus less shortage must be the sum of the differences" |
| C15 | the request / the result | `ensures sign(result.deposit) >= 0 && in_notes(result.deposit)` | `check_result`: `not (result.deposit >= 0 and in_notes(result.deposit))`, "the deposit must be a number of 5-euro notes" |
| C16 | the request / the result | `ensures result.deposit + result.next_float == counted.cash` | `check_result`: `not result.deposit + result.next_float == counted.cash`, "deposit and next float must be the cash counted" |
| C17 | the request / the result | `ensures sign(result.deposit) == 0 \|\| result.next_float >= float_target` | `check_result`: `not (result.deposit == 0 or result.next_float >= request.float_target)`, "a deposit must leave the target float in the drawer" |
