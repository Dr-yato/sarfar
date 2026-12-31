# t57_contract_revenue: the rules on both sides (never shown to the model)

One row for each rule, in the order in which both sides check them. `parity.py` reads this table, compares it with
`sig.sfr` and `sig.py`, and runs every pair on good and bad values. The Python side raises when the condition holds.

| Rule | Declared on | SARFAR | Python: where, condition, message |
|---|---|---|---|
| C1 | Change | `invariant effective <= new_end` | `Change.__post_init__`: `not self.effective <= self.new_end`, "a change must not start after the new end" |
| C2 | Cancellation | `invariant refund_pct >= 0d && refund_pct <= 100d` | `Cancellation.__post_init__`: `not 0 <= self.refund_pct <= 100`, "the refund must be from 0 to 100 percent" |
| C3 | the request / the result | `requires start <= end` | `check_request`: `not r.start <= r.end`, "the contract must not end before it starts" |
| C4 | the request / the result | `requires sign(price) > 0` | `check_request`: `not r.price > 0`, "the price must be above zero" |
| C5 | the request / the result | `requires changes_rise(start, &changes)` | `check_request`: `not changes_rise(r.start, r.changes)`, "the changes must follow the start and each other in time" |
| C6 | the request / the result | `requires changes_before_end(end, &changes)` | `check_request`: `not changes_before_end(r.end, r.changes)`, "a change starts after the contract has ended" |
| C7 | the request / the result | `requires cancelled_in_term(start, end, &changes, &cancellation)` | `check_request`: `not cancelled_in_term(r.start, r.end, r.changes, r.cancellation)`, "the last day of service is outside the terms in force" |
| C8 | the request / the result | `ensures len(result.months) >= 1` | `check_result`: `not len(months) >= 1`, "the schedule must have a month" |
| C9 | the request / the result | `ensures month_after_month(start, &result.months)` | `check_result`: `not month_after_month(request.start, months)`, "the months must follow each other from the month of the start" |
| C10 | the request / the result | `ensures all(&result.months, fn(m) { sign(m.revenue) >= 0 && sign(m.cancellation_fee) >= 0 && sign(m.deferred) >= 0 })` | `check_result`: `not all(m.revenue >= 0 and m.cancellation_fee >= 0 and m.deferred >= 0 for m in months)`, "no amount of a month may be negative" |
| C11 | the request / the result | `ensures sign(result.refund) >= 0` | `check_result`: `not result.refund >= 0`, "the refund must not be negative" |
| C12 | the request / the result | `ensures result.total_revenue == sum(map(&result.months, fn(m) { m.revenue }))` | `check_result`: `not result.total_revenue == sum(m.revenue for m in months)`, "the total revenue must be the sum of the months" |
| C13 | the request / the result | `ensures result.total_fees == sum(map(&result.months, fn(m) { m.cancellation_fee }))` | `check_result`: `not result.total_fees == sum(m.cancellation_fee for m in months)`, "the total fees must be the sum of the months" |
| C14 | the request / the result | `ensures cancellation.is_some() \|\| sign(result.total_fees) == 0 && sign(result.refund) == 0` | `check_result`: `not (request.cancellation is not None or result.total_fees == 0 and result.refund == 0)`, "without a cancellation there is no fee and no refund" |
| C15 | the request / the result | `ensures result.total_revenue + result.total_fees + result.refund == sum(map(&changes, fn(c) { c.added }), price)` | `check_result`: `not result.total_revenue + result.total_fees + result.refund == request.price + sum(c.added for c in request.changes)`, "revenue, fees and refund must add up to the price with all changes" |
| C16 | the request / the result | `ensures sign(result.months[len(result.months) - 1].deferred) == 0` | `check_result`: `not months[-1].deferred == 0`, "nothing may stay deferred after the last month" |
