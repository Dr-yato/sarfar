# t56_loan_holiday: the rules on both sides (never shown to the model)

One row for each rule, in the order in which both sides check them. `parity.py` reads this table, compares it with
`sig.sfr` and `sig.py`, and runs every pair on good and bad values. The Python side raises when the condition holds.

| Rule | Declared on | SARFAR | Python: where, condition, message |
|---|---|---|---|
| C1 | ExtraRepayment | `invariant number >= 1` | `ExtraRepayment.__post_init__`: `not self.number >= 1`, "an extra repayment belongs to an instalment from 1" |
| C2 | ExtraRepayment | `invariant sign(amount) > 0` | `ExtraRepayment.__post_init__`: `not self.amount > 0`, "an extra repayment must be above zero" |
| C3 | the request / the result | `requires sign(loan) > 0` | `check_request`: `not r.loan > 0`, "the loan must be above zero" |
| C4 | the request / the result | `requires annual_rate >= 0d && annual_rate <= 25d` | `check_request`: `not 0 <= r.annual_rate <= 25`, "the annual rate must be from 0 to 25 percent" |
| C5 | the request / the result | `requires months >= 2 && months <= 480` | `check_request`: `not 2 <= r.months <= 480`, "a loan has from 2 to 480 instalments" |
| C6 | the request / the result | `requires sign(instalment) > 0` | `check_request`: `not r.instalment > 0`, "the instalment must be above zero" |
| C7 | the request / the result | `requires len(holidays) <= 3` | `check_request`: `not len(r.holidays) <= 3`, "at most three holiday months" |
| C8 | the request / the result | `requires all(&holidays, fn(n) { n >= 1 && n < months })` | `check_request`: `not all(1 <= n < r.months for n in r.holidays)`, "a holiday month must be an instalment before the last" |
| C9 | the request / the result | `requires distinct(clone(holidays))` | `check_request`: `not distinct(r.holidays)`, "a holiday month is given twice" |
| C10 | the request / the result | `requires all(&extra_repayments, fn(e) { e.number <= months })` | `check_request`: `not all(e.number <= r.months for e in r.extra_repayments)`, "an extra repayment after the last instalment" |
| C11 | the request / the result | `requires distinct(map(&extra_repayments, fn(e) { e.number }))` | `check_request`: `not distinct([e.number for e in r.extra_repayments])`, "two extra repayments with the same instalment" |
| C12 | the request / the result | `ensures len(result.lines) >= 1 && len(result.lines) <= months` | `check_result`: `not 1 <= len(lines) <= request.months`, "the schedule must have from 1 to `months` lines" |
| C13 | the request / the result | `ensures in_sequence(&result.lines)` | `check_result`: `not in_sequence(lines)`, "the lines must be numbered from 1 and each due later than the one before" |
| C14 | the request / the result | `ensures result.lines[0].due_date == first_due` | `check_result`: `not lines[0].due_date == request.first_due`, "the first line must be due on the first due date" |
| C15 | the request / the result | `ensures all(&result.lines, fn(l) { sign(l.interest) >= 0 && sign(l.interest_paid) >= 0 && sign(l.principal) >= 0 && sign(l.interest_set_aside) >= 0 })` | `check_result`: `not all(l.interest >= 0 and l.interest_paid >= 0 and l.principal >= 0 and l.interest_set_aside >= 0 for l in lines)`, "no amount of a line may be negative" |
| C16 | the request / the result | `ensures all(&result.lines, fn(l) { l.payment == l.interest_paid + l.principal })` | `check_result`: `not all(l.payment == l.interest_paid + l.principal for l in lines)`, "a payment must be its interest and its principal" |
| C17 | the request / the result | `ensures nothing_paid_in(&holidays, &result.lines)` | `check_result`: `not nothing_paid_in(request.holidays, lines)`, "nothing may be paid in a holiday month" |
| C18 | the request / the result | `ensures balances_follow(loan, &result.lines)` | `check_result`: `not balances_follow(request.loan, lines)`, "each balance must be the one before less principal and extra repayment" |
| C19 | the request / the result | `ensures sign(result.lines[len(result.lines) - 1].balance) == 0` | `check_result`: `not lines[-1].balance == 0`, "the last balance must be zero" |
| C20 | the request / the result | `ensures sign(result.lines[len(result.lines) - 1].interest_set_aside) == 0` | `check_result`: `not lines[-1].interest_set_aside == 0`, "no interest may be left at the end" |
| C21 | the request / the result | `ensures result.total_interest == sum(map(&result.lines, fn(l) { l.interest }))` | `check_result`: `not result.total_interest == sum(l.interest for l in lines)`, "the total interest must be the sum of the interest charged" |
| C22 | the request / the result | `ensures result.total_interest == sum(map(&result.lines, fn(l) { l.interest_paid }))` | `check_result`: `not result.total_interest == sum(l.interest_paid for l in lines)`, "the total interest must be the sum of the interest paid" |
| C23 | the request / the result | `ensures result.total_paid == sum(map(&result.lines, fn(l) { l.payment + l.extra }))` | `check_result`: `not result.total_paid == sum(l.payment + l.extra for l in lines)`, "the total paid must be the sum of payments and extra repayments" |
| C24 | the request / the result | `ensures sum(map(&result.lines, fn(l) { l.extra })) == sum(map(&extra_repayments, fn(e) { e.amount }), money(0d, "EUR"))` | `check_result`: `not sum(l.extra for l in lines) == sum(e.amount for e in request.extra_repayments)`, "every extra repayment must be in the schedule" |
