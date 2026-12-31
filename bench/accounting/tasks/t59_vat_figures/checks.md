# t59_vat_figures: the rules on both sides (never shown to the model)

One row for each rule, in the order in which both sides check them. `parity.py` reads this table, compares it with
`sig.sfr` and `sig.py`, and runs every pair on good and bad values. The Python side raises when the condition holds.

| Rule | Declared on | SARFAR | Python: where, condition, message |
|---|---|---|---|
| C1 | Document | `invariant sign(net) >= 0 && sign(vat) >= 0` | `Document.__post_init__`: `not (self.net >= 0 and self.vat >= 0)`, "the amounts of a document must not be negative" |
| C2 | BadDebt | `invariant sign(unpaid) > 0` | `BadDebt.__post_init__`: `not self.unpaid > 0`, "the unpaid amount must be above zero" |
| C3 | BadDebt | `invariant written_off >= due` | `BadDebt.__post_init__`: `not self.written_off >= self.due`, "an invoice must not be written off before it is due" |
| C4 | the request / the result | `requires period_start <= period_end` | `check_request`: `not r.period_start <= r.period_end`, "the period must not end before it starts" |
| C5 | the request / the result | `requires len(rates) >= 1 && all(&rates, fn(r) { r >= 0d && r <= 100d })` | `check_request`: `not (len(r.rates) >= 1 and all(0 <= x <= 100 for x in r.rates))`, "there must be rates, from 0 to 100 percent" |
| C6 | the request / the result | `requires no_rate_twice(&rates)` | `check_request`: `not no_rate_twice(r.rates)`, "a rate is given twice" |
| C7 | the request / the result | `requires distinct(map(&documents, fn(d) { d.number }))` | `check_request`: `not distinct([d.number for d in r.documents])`, "a document number is given twice" |
| C8 | the request / the result | `requires distinct(map(&bad_debts, fn(b) { b.invoice }))` | `check_request`: `not distinct([b.invoice for b in r.bad_debts])`, "a bad debt is given twice" |
| C9 | the request / the result | `requires rates_listed(&documents, &bad_debts, &rates)` | `check_request`: `not rates_listed(r.documents, r.bad_debts, r.rates)`, "a rate that is not one of the rates in force" |
| C10 | the request / the result | `requires all(&corrections, fn(c) { c.period_end < period_start })` | `check_request`: `not all(c.period_end < r.period_start for c in r.corrections)`, "a correction must be of an earlier period" |
| C11 | the request / the result | `requires sign(correction_limit) >= 0` | `check_request`: `not r.correction_limit >= 0`, "the limit must not be negative" |
| C12 | the request / the result | `ensures map(&result.rates, fn(r) { r.rate }) == rates` | `check_result`: `not [r.rate for r in result.rates] == request.rates`, "there must be one line for each rate, in the order of the request" |
| C13 | the request / the result | `ensures all(&result.rates, fn(r) { whole_euros(r.base) })` | `check_result`: `not all(whole_euros(r.base) for r in result.rates)`, "a base must be in whole euros" |
| C14 | the request / the result | `ensures all(&result.rates, fn(r) { sign(r.tax) == 0 \|\| sign(r.tax) == sign(r.base) })` | `check_result`: `not all(r.tax == 0 or (r.tax > 0) == (r.base > 0) and r.base != 0 for r in result.rates)`, "a tax must have the sign of its base" |
| C15 | the request / the result | `ensures result.output_tax == sum(map(&result.rates, fn(r) { r.tax }))` | `check_result`: `not result.output_tax == sum(r.tax for r in result.rates)`, "the output tax must be the sum of the lines" |
| C16 | the request / the result | `ensures result.corrections == sum(map(&corrections, fn(c) { c.amount }), money(0d, "EUR"))` | `check_result`: `not result.corrections == sum(c.amount for c in request.corrections)`, "the corrections must be the sum of those in the request" |
| C17 | the request / the result | `ensures result.payable == result.output_tax - result.input_tax + result.corrections` | `check_result`: `not result.payable == result.output_tax - result.input_tax + result.corrections`, "payable must be output tax less input tax plus corrections" |
| C18 | the request / the result | `ensures shared_out(map(&documents, fn(d) { d.number }), &result.reported, &result.left_out)` | `check_result`: `not shared_out([d.number for d in request.documents], result.reported, result.left_out)`, "every document must be either reported or left out, in order" |
| C19 | the request / the result | `ensures shared_out(map(&bad_debts, fn(b) { b.invoice }), &result.debts_relieved, &result.debts_waiting)` | `check_result`: `not shared_out([b.invoice for b in request.bad_debts], result.debts_relieved, result.debts_waiting)`, "every bad debt must be either relieved or waiting, in order" |
