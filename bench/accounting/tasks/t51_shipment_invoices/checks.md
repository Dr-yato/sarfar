# t51: the same rules on both sides (never shown to the model)

Every `invariant` (I), `requires` (R) and `ensures` (E) of `sig.sfr` with its check in `sig.py`, in the order in which both
sides test them. An invariant is `__post_init__` of the same class; a broken I or R is a `ValueError`, a broken E is
`CheckFailed`. `parity.py` runs a value that passes and one that fails for each row, and disturbed results of all cases,
through both sides.

| Rule | Where | SARFAR | Python condition | Message in Python |
|---|---|---|---|---|
| I1 | `OrderLine` | `invariant quantity > 0` | `self.quantity > 0` | the ordered quantity must be above zero |
| I2 | `OrderLine` | `invariant sign(unit_price) >= 0` | `self.unit_price >= 0` | the unit price must not be negative |
| I3 | `OrderLine` | `invariant discount_pct >= 0d && discount_pct <= 100d` | `(self.discount_pct >= 0 and self.discount_pct <= 100)` | the discount must be from 0 to 100 percent |
| I4 | `Order` | `invariant sign(freight) >= 0` | `self.freight >= 0` | the freight must not be negative |
| I5 | `Order` | `invariant sign(prepayment) >= 0` | `self.prepayment >= 0` | the prepayment must not be negative |
| I6 | `ShippedLine` | `invariant quantity > 0` | `self.quantity > 0` | the shipped quantity must be above zero |
| I7 | `Shipment` | `invariant len(lines) > 0` | `len(self.lines) > 0` | the shipment has no lines |
| R1 | `check_request` | `requires sign(credit_limit) >= 0` | `request.credit_limit >= 0` | the credit limit must not be negative |
| R2 | `check_request` | `requires sign(open_balance) >= 0` | `request.open_balance >= 0` | the open balance must not be negative |
| R3 | `check_request` | `requires lines_are_different(&order.lines)` | `lines_are_different(request.order.lines)` | an order line is there twice |
| R4 | `check_request` | `requires shipments_are_different(&shipments)` | `shipments_are_different(request.shipments)` | a shipment is there twice |
| R5 | `check_request` | `requires shipments_fit_order(&shipments, &order)` | `shipments_fit_order(request.shipments, request.order)` | a shipment does not fit the order |
| E1 | `check_result` | `ensures len(result.invoices) + len(result.held) == len(shipments)` | `len(invoices) + len(result.held) == len(request.shipments)` | a shipment is missing or too many |
| E2 | `check_result` | `ensures every_shipment_once(&shipments, &result)` | `every_shipment_once(request.shipments, result)` | every shipment must be there once, invoiced or held |
| E3 | `check_result` | `ensures in_date_order(&result.invoices)` | `in_date_order(invoices)` | the invoices are not in date order |
| E4 | `check_result` | `ensures all(&result.invoices, fn(i) { sign(i.goods) >= 0 && sign(i.freight) >= 0 && sign(i.prepayment_used) >= 0 && sign(i.to_pay) >= 0 })` | `all(i.goods >= 0 and i.freight >= 0 and i.prepayment_used >= 0 and i.to_pay >= 0 for i in invoices)` | an invoice has a negative amount |
| E5 | `check_result` | `ensures all(&result.invoices, fn(i) { i.to_pay == i.goods + i.freight - i.prepayment_used })` | `all(i.to_pay == i.goods + i.freight - i.prepayment_used for i in invoices)` | the parts of an invoice do not add up |
| E6 | `check_result` | `ensures sum(map(&result.invoices, fn(i) { i.goods }), money(0d, "EUR")) <= order_value(&order)` | `sum(i.goods for i in invoices) <= order_value(request.order)` | more goods are billed than the order is worth |
| E7 | `check_result` | `ensures sum(map(&result.invoices, fn(i) { i.freight }), money(0d, "EUR")) <= order.freight` | `sum(i.freight for i in invoices) <= request.order.freight` | more freight is billed than agreed |
| E8 | `check_result` | `ensures sign(result.prepayment_left) >= 0` | `result.prepayment_left >= 0` | more prepayment is used than there is |
| E9 | `check_result` | `ensures sum(map(&result.invoices, fn(i) { i.prepayment_used }), result.prepayment_left) == order.prepayment` | `sum(i.prepayment_used for i in invoices) + result.prepayment_left == request.order.prepayment` | the prepayment does not add up |
| E10 | `check_result` | `ensures sum(map(&result.invoices, fn(i) { i.to_pay }), open_balance) == result.balance_after` | `sum(i.to_pay for i in invoices) + request.open_balance == result.balance_after` | the balance does not add up |
| E11 | `check_result` | `ensures result.balance_after <= credit_limit \|\| result.balance_after == open_balance` | `(result.balance_after <= request.credit_limit or result.balance_after == request.open_balance)` | the credit limit is passed |
