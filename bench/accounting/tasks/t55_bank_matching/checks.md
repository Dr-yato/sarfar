# t55: the same rules on both sides (never shown to the model)

Every `invariant` (I), `requires` (R) and `ensures` (E) of `sig.sfr` with its check in `sig.py`, in the order in which both
sides test them. An invariant is `__post_init__` of the same class; a broken I or R is a `ValueError`, a broken E is
`CheckFailed`. `parity.py` runs a value that passes and one that fails for each row, and disturbed results of all cases,
through both sides.

| Rule | Where | SARFAR | Python condition | Message in Python |
|---|---|---|---|---|
| I1 | `Line` | `invariant sign(amount) != 0` | `self.amount != 0` | the amount of a line must not be zero |
| I2 | `Line` | `invariant numbers_are_different(&references)` | `numbers_are_different(self.references)` | a line names a number twice |
| I3 | `Invoice` | `invariant sign(open) > 0 && open <= original` | `(self.open > 0 and self.open <= self.original)` | the open amount must be above zero and not above the original amount |
| R1 | `check_request` | `requires sign(tolerance_amount) >= 0` | `request.tolerance_amount >= 0` | the tolerance amount must not be negative |
| R2 | `check_request` | `requires tolerance_pct >= 0d && tolerance_pct <= 100d` | `(request.tolerance_pct >= 0 and request.tolerance_pct <= 100)` | the tolerance percentage must be from 0 to 100 |
| R3 | `check_request` | `requires lines_are_different(&lines)` | `lines_are_different(request.lines)` | a line is there twice |
| R4 | `check_request` | `requires invoices_are_different(&invoices)` | `invoices_are_different(request.invoices)` | an invoice is there twice |
| R5 | `check_request` | `requires sum(map(&lines, fn(l) { l.amount }), opening_balance) == closing_balance` | `sum(l.amount for l in request.lines) + request.opening_balance == request.closing_balance` | the lines do not lead from the opening to the closing balance |
| E1 | `check_result` | `ensures lines_match(&result.lines, &lines)` | `lines_match(result.lines, request.lines)` | the lines are not those of the statement in their order |
| E2 | `check_result` | `ensures invoices_match(&result.invoices, &invoices)` | `invoices_match(result.invoices, request.invoices)` | the invoices are not those of the request in their order |
| E3 | `check_result` | `ensures payments_in_order(&result.lines)` | `payments_in_order(result.lines)` | a payment is not above zero, a write-off is negative, or a line pays an invoice twice |
| E4 | `check_result` | `ensures payments_are_known(&result.lines, &invoices)` | `payments_are_known(result.lines, request.invoices)` | a payment is for an invoice that is not in the request |
| E5 | `check_result` | `ensures nothing_overspent(&result.lines, &lines)` | `nothing_overspent(result.lines, request.lines)` | a line pays more than there is, or money out pays an invoice |
| E6 | `check_result` | `ensures lines_add_up(&result.lines, &lines)` | `lines_add_up(result.lines, request.lines)` | the parts of a line do not add up |
| E7 | `check_result` | `ensures all(&result.invoices, fn(v) { sign(v.open) >= 0 })` | `all(s.open >= 0 for s in result.invoices)` | an invoice is overpaid |
| E8 | `check_result` | `ensures invoices_add_up(&result, &invoices)` | `invoices_add_up(result, request.invoices)` | the parts of an invoice do not add up |
| E9 | `check_result` | `ensures write_offs_are_small(&result.lines, tolerance_amount)` | `write_offs_are_small(result.lines, request.tolerance_amount)` | more than the tolerance amount is written off |
| E10 | `check_result` | `ensures result.total_written_off == total_written_off(&result.lines)` | `result.total_written_off == total_written_off(result.lines)` | the total written off does not add up |
| E11 | `check_result` | `ensures result.total_unapplied == sum(map(&result.lines, fn(l) { max(l.unapplied, money(0d, "EUR")) }), money(0d, "EUR"))` | `result.total_unapplied == sum(max(m.unapplied, Decimal(0)) for m in result.lines)` | the total unapplied does not add up |
