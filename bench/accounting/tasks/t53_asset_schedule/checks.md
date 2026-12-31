# t53: the same rules on both sides (never shown to the model)

Every `invariant` (I), `requires` (R) and `ensures` (E) of `sig.sfr` with its check in `sig.py`, in the order in which both
sides test them. An invariant is `__post_init__` of the same class; a broken I or R is a `ValueError`, a broken E is
`CheckFailed`. `parity.py` runs a value that passes and one that fails for each row, and disturbed results of all cases,
through both sides.

| Rule | Where | SARFAR | Python condition | Message in Python |
|---|---|---|---|---|
| I1 | `LifeChange` | `invariant life_months > 0` | `self.life_months > 0` | the new useful life must be at least one month |
| I2 | `Sale` | `invariant sign(proceeds) >= 0` | `self.proceeds >= 0` | the proceeds must not be negative |
| I3 | `Asset` | `invariant sign(cost) > 0` | `self.cost > 0` | the cost must be above zero |
| I4 | `Asset` | `invariant sign(residual) >= 0 && residual <= cost` | `(self.residual >= 0 and self.residual <= self.cost)` | the residual value must be from zero to the cost |
| I5 | `Asset` | `invariant life_months > 0` | `self.life_months > 0` | the useful life must be at least one month |
| I6 | `Asset` | `invariant dates_in_order(bought_on, &life_change, &sale)` | `dates_in_order(self.bought_on, self.life_change, self.sale)` | the dates of the asset are not in order |
| R1 | `check_request` | `requires for_year >= 1900 && for_year <= 2200` | `(request.for_year >= 1900 and request.for_year <= 2200)` | the year must be from 1900 to 2200 |
| R2 | `check_request` | `requires assets_are_different(&assets)` | `assets_are_different(request.assets)` | an asset is there twice |
| E1 | `check_result` | `ensures rows_follow_request(&result.rows, &assets)` | `rows_follow_request(rows, request.assets)` | the rows are not assets of the request in their order |
| E2 | `check_result` | `ensures all(&result.rows, fn(r) { sign(r.opening) >= 0 && sign(r.addition) >= 0 && sign(r.depreciation) >= 0 && sign(r.disposal) >= 0 && sign(r.closing) >= 0 })` | `all(r.opening >= 0 and r.addition >= 0 and r.depreciation >= 0 and r.disposal >= 0 and r.closing >= 0 for r in rows)` | a column is negative |
| E3 | `check_result` | `ensures all(&result.rows, fn(r) { r.opening + r.addition - r.depreciation - r.disposal == r.closing })` | `all(r.opening + r.addition - r.depreciation - r.disposal == r.closing for r in rows)` | a row does not add up |
| E4 | `check_result` | `ensures values_in_range(&result.rows, &assets)` | `values_in_range(rows, request.assets)` | a book value is above the cost or below the residual value |
| E5 | `check_result` | `ensures all(&result.rows, fn(r) { sign(r.disposal) == 0 \|\| r.gain_or_loss.is_some() })` | `all(r.disposal == 0 or r.gain_or_loss is not None for r in rows)` | a disposal has no gain or loss |
| E6 | `check_result` | `ensures all(&result.rows, fn(r) { sign(r.closing) == 0 \|\| r.gain_or_loss.is_none() })` | `all(r.closing == 0 or r.gain_or_loss is None for r in rows)` | an asset that was sold is still on the books |
| E7 | `check_result` | `ensures totals_add_up(&result)` | `totals_add_up(result)` | the totals do not add up |
