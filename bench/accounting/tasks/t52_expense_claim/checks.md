# t52: the same rules on both sides (never shown to the model)

Every `invariant` (I), `requires` (R) and `ensures` (E) of `sig.sfr` with its check in `sig.py`, in the order in which both
sides test them. An invariant is `__post_init__` of the same class; a broken I or R is a `ValueError`, a broken E is
`CheckFailed`. `parity.py` runs a value that passes and one that fails for each row, and disturbed results of all cases,
through both sides.

| Rule | Where | SARFAR | Python condition | Message in Python |
|---|---|---|---|---|
| I1 | `Rates` | `invariant sign(partial_rate) >= 0 && partial_rate <= full_rate` | `(self.partial_rate >= 0 and self.partial_rate <= self.full_rate)` | the partial rate must be from zero to the full rate |
| I2 | `Rates` | `invariant sign(hotel_cap) >= 0 && sign(local_cap) >= 0` | `(self.hotel_cap >= 0 and self.local_cap >= 0)` | a cap must not be negative |
| I3 | `Rates` | `invariant sign(manager_limit) >= 0 && manager_limit <= director_limit` | `(self.manager_limit >= 0 and self.manager_limit <= self.director_limit)` | the manager limit must be from zero to the director limit |
| I4 | `Receipt` | `invariant contains(["ticket", "hotel", "local", "meal"], kind)` | `self.kind in ("ticket", "hotel", "local", "meal")` | unknown kind of receipt |
| I5 | `Receipt` | `invariant sign(amount) > 0` | `self.amount > 0` | the amount of a receipt must be above zero |
| I6 | `Receipt` | `invariant kind != "hotel" \|\| nights > 0` | `(self.kind != "hotel" or self.nights > 0)` | a hotel receipt needs its nights |
| I7 | `Receipt` | `invariant kind == "hotel" \|\| nights == 0` | `(self.kind == "hotel" or self.nights == 0)` | only a hotel receipt has nights |
| R1 | `check_request` | `requires first_day <= last_day` | `request.first_day <= request.last_day` | the trip ends before it starts |
| R2 | `check_request` | `requires last_day <= submitted_on` | `request.last_day <= request.submitted_on` | the claim was submitted before the trip ended |
| R3 | `check_request` | `requires sign(advance) >= 0` | `request.advance >= 0` | the advance must not be negative |
| R4 | `check_request` | `requires receipts_are_different(&receipts)` | `receipts_are_different(request.receipts)` | a receipt is there twice |
| R5 | `check_request` | `requires all(&receipts, fn(r) { r.day <= last_day && (r.day >= first_day \|\| r.kind == "ticket") })` | `all(r.day <= request.last_day and (r.day >= request.first_day or r.kind == "ticket") for r in request.receipts)` | a receipt is dated outside the trip |
| R6 | `check_request` | `requires meals_fit_trip(&meals, first_day, last_day)` | `meals_fit_trip(request.meals, request.first_day, request.last_day)` | the provided meals do not fit the trip |
| E1 | `check_result` | `ensures covers_trip(&result.days, first_day, last_day)` | `covers_trip(result.days, request.first_day, request.last_day)` | the days are not the days of the trip |
| E2 | `check_result` | `ensures all(&result.days, fn(d) { sign(d.allowance) >= 0 })` | `all(d.allowance >= 0 for d in result.days)` | an allowance is negative |
| E3 | `check_result` | `ensures answers_claim(&result.receipts, &receipts)` | `answers_claim(result.receipts, request.receipts)` | the receipts are not those of the claim |
| E4 | `check_result` | `ensures all(&result.receipts, fn(r) { sign(r.paid) >= 0 && sign(r.not_paid) >= 0 && r.paid + r.not_paid == r.claimed })` | `all(r.paid >= 0 and r.not_paid >= 0 and r.paid + r.not_paid == r.claimed for r in result.receipts)` | the parts of a receipt do not add up |
| E5 | `check_result` | `ensures hotels_within_cap(&result.receipts, &receipts, rates.hotel_cap)` | `hotels_within_cap(result.receipts, request.receipts, request.rates.hotel_cap)` | a hotel is paid above the cap |
| E6 | `check_result` | `ensures local_within_cap(&result.receipts, &receipts, rates.local_cap)` | `local_within_cap(result.receipts, request.receipts, request.rates.local_cap)` | the local receipts of a day are paid above the cap |
| E7 | `check_result` | `ensures result.total == sum(map(&result.days, fn(d) { d.allowance }), sum(map(&result.receipts, fn(r) { r.paid }), money(0d, "EUR")))` | `result.total == sum(d.allowance for d in result.days) + sum(r.paid for r in result.receipts)` | the total is not the sum of its parts |
| E8 | `check_result` | `ensures sign(result.to_employee) >= 0 && sign(result.to_company) >= 0` | `(result.to_employee >= 0 and result.to_company >= 0)` | a settlement amount is negative |
| E9 | `check_result` | `ensures sign(result.to_employee) == 0 \|\| sign(result.to_company) == 0` | `(result.to_employee == 0 or result.to_company == 0)` | the settlement goes both ways |
| E10 | `check_result` | `ensures result.to_employee - result.to_company == result.total - advance` | `result.to_employee - result.to_company == result.total - request.advance` | the settlement is not the total less the advance |
| E11 | `check_result` | `ensures contains(["none", "manager", "director"], result.approval)` | `result.approval in ("none", "manager", "director")` | unknown approval |
