# t54: the same rules on both sides (never shown to the model)

Every `invariant` (I), `requires` (R) and `ensures` (E) of `sig.sfr` with its check in `sig.py`, in the order in which both
sides test them. An invariant is `__post_init__` of the same class; a broken I or R is a `ValueError`, a broken E is
`CheckFailed`. `parity.py` runs a value that passes and one that fails for each row, and disturbed results of all cases,
through both sides.

| Rule | Where | SARFAR | Python condition | Message in Python |
|---|---|---|---|---|
| I1 | `Tier` | `invariant sign(start) >= 0` | `self.start >= 0` | the start of a tier must not be negative |
| I2 | `Tier` | `invariant pct >= 0d && pct <= 100d` | `(self.pct >= 0 and self.pct <= 100)` | the percentage of a tier must be from 0 to 100 |
| I3 | `Customer` | `invariant sign(guaranteed_minimum) >= 0` | `self.guaranteed_minimum >= 0` | the guaranteed minimum must not be negative |
| I4 | `Customer` | `invariant sign(paid_on_account) >= 0` | `self.paid_on_account >= 0` | the payment on account must not be negative |
| I5 | `Document` | `invariant contains(["invoice", "return"], kind)` | `self.kind in ("invoice", "return")` | unknown kind of document |
| I6 | `Document` | `invariant sign(amount) > 0` | `self.amount > 0` | the amount of a document must be above zero |
| I7 | `Document` | `invariant kind != "return" \|\| invoice_number.is_some()` | `(self.kind != "return" or self.invoice_number is not None)` | a return must name its invoice |
| I8 | `Document` | `invariant kind != "invoice" \|\| invoice_number.is_none()` | `(self.kind != "invoice" or self.invoice_number is None)` | an invoice must not name an invoice |
| R1 | `check_request` | `requires len(tiers) > 0` | `len(request.tiers) > 0` | there are no tiers |
| R2 | `check_request` | `requires tiers_rise(&tiers)` | `tiers_rise(request.tiers)` | the tiers are not in rising order |
| R3 | `check_request` | `requires customers_are_different(&customers)` | `customers_are_different(request.customers)` | a customer is there twice |
| R4 | `check_request` | `requires all(&customers, fn(c) { year(c.joined_on) <= for_year })` | `all(c.joined_on.year <= request.for_year for c in request.customers)` | a customer joined after the year |
| R5 | `check_request` | `requires documents_are_different(&documents)` | `documents_are_different(request.documents)` | a document is there twice |
| R6 | `check_request` | `requires customers_are_known(&documents, &customers)` | `customers_are_known(request.documents, request.customers)` | a document is of a customer who is not in the request |
| R7 | `check_request` | `requires returns_have_invoices(&documents)` | `returns_have_invoices(request.documents)` | a return does not fit its invoice |
| E1 | `check_result` | `ensures rows_match(&result.rows, &customers)` | `rows_match(rows, request.customers)` | the rows are not the customers of the request in their order |
| E2 | `check_result` | `ensures all(&result.rows, fn(r) { sign(r.turnover) >= 0 && sign(r.tier_rebate) >= 0 && sign(r.to_pay) >= 0 && sign(r.carried_forward) >= 0 })` | `all(r.turnover >= 0 and r.tier_rebate >= 0 and r.to_pay >= 0 and r.carried_forward >= 0 for r in rows)` | a row has a negative amount |
| E3 | `check_result` | `ensures turnover_was_invoiced(&result.rows, &documents)` | `turnover_was_invoiced(rows, request.documents)` | a turnover is above what was invoiced |
| E4 | `check_result` | `ensures within_highest_tier(&result.rows, &tiers)` | `within_highest_tier(rows, request.tiers)` | a tier rebate is above the highest percentage |
| E5 | `check_result` | `ensures all(&result.rows, fn(r) { r.rebate >= r.tier_rebate })` | `all(r.rebate >= r.tier_rebate for r in rows)` | a rebate is below the tier rebate |
| E6 | `check_result` | `ensures within_guarantee(&result.rows, &customers)` | `within_guarantee(rows, request.customers)` | a rebate is above the guaranteed minimum and the tier rebate |
| E7 | `check_result` | `ensures all(&result.rows, fn(r) { sign(r.to_pay) == 0 \|\| sign(r.carried_forward) == 0 })` | `all(r.to_pay == 0 or r.carried_forward == 0 for r in rows)` | a customer has both an amount to pay and one carried forward |
| E8 | `check_result` | `ensures accounts_settle(&result.rows, &customers)` | `accounts_settle(rows, request.customers)` | the payment on account is not settled |
| E9 | `check_result` | `ensures sum(map(&result.rows, fn(r) { r.to_pay }), money(0d, "EUR")) == result.total_to_pay` | `sum(r.to_pay for r in rows) == result.total_to_pay` | the total to pay does not add up |
| E10 | `check_result` | `ensures sum(map(&result.rows, fn(r) { r.carried_forward }), money(0d, "EUR")) == result.total_carried_forward` | `sum(r.carried_forward for r in rows) == result.total_carried_forward` | the total carried forward does not add up |
