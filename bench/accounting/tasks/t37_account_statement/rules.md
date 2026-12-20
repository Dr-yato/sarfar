# t37 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Statement entries are in booking-date order, not value-date order and not input order. | Ticket ("by booking date") | No |
| R2 | Entries booked on the same day keep their input order (a stable sort). | Ticket ("keep the order in which the core system gives them") | No |
| R3 | Only entries with a booking date from the first to the last day of the period, both included, are on the statement and in the balances. Entries booked before or after are ignored entirely. | Ticket | No. No test has an out-of-period entry whose value date falls inside the period, so the value-dated balance cannot be argued either way. |
| R4 | The running balance starts at the opening balance and adds each entry's signed amount in statement order; the booked balance is the last running balance (or the opening balance when there are no entries). | Ticket | No |
| R5 | Value-dated balance = booked balance − the entries on the statement whose value date is after the last day, credits and debits alike. An earlier value date (even before the period) changes nothing. | Ticket ("without the entries whose value date is after the last day of the period") | No |
| R6 | A hold is open at the end of the last day when it was authorised on or before that day, the last day is no later than authorisation + 7 days, and it was not collected on or before that day. A hold authorised before the period counts the same way. | Ticket ("counts from the day of the authorisation", "on the day the merchant collects … the hold is gone", "stays for seven days after the day of the authorisation and is gone from the eighth day on", with the 24 March example) | Mild. "The seventh day after" 24 March is 31 March, so the hold is still open at the end of 31 March. Two tests sit on that boundary (and one more in the weekly case). |
| R7 | Available = booked balance + overdraft limit − open holds − credits on the statement with a value date after the last day. It can be negative. | Ticket | No |
| R8 | Debits with a value date after the last day are not added back to the available balance. | Ticket ("Debits reduce the available balance as soon as they are booked") | No |
| R9 | Days are calendar days, so leap years count. | Standard practice | No |

**Coordinator's note, 2026-12-16.** The first wording of R6 ("the hold lapses at the end of the seventh day after the authorisation") could be read two ways against closing figures "as at the end of the last day": a blind solver read the hold as gone at the close of the seventh day and failed three tests. The ticket now states the rule with an example date. Expected results are unchanged.
