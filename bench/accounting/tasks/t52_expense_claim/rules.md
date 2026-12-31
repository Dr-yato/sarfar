# t52 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Full rate for each day, partial rate for the first and the last; one partial rate for a one-day trip. | Ticket ("A one-day trip is one partial day") | No |
| R2 | Breakfast 20%, lunch 40%, dinner 40% of the full rate, each rounded half away from zero, taken off the day's allowance, which stops at zero. | Ticket ("of the full rate, on a partial day too; round each reduction") | No. A tie at half a cent cannot occur with these percentages. |
| R3 | A hotel receipt is paid up to cap × its nights, each receipt by itself. | Ticket ("the nights on that receipt", "does not make room") | No |
| R4 | Local receipts of one day share one cap, in the order of the claim. | Ticket ("for all local receipts of one day together") | No |
| R5 | `meal` receipts are paid nothing; `ticket` receipts in full. | Ticket | No |
| R6 | Dated more than 90 days before the submission: paid nothing, whatever the kind. 90 days is still paid. | Ticket ("more than 90 days before the day of submission") | No |
| R7 | Approval by the sum of all receipts as claimed, without allowances: ≤ manager limit `none`, ≤ director limit `manager`, else `director`; at least `manager` when a hotel receipt is above its cap, late or not. | Ticket | No: "up to" and "above" settle the limits. |
| R8 | total − advance goes to the employee when positive, to the company when negative. | Ticket | No |
| R9 | Everything under "What must be refused" is refused by reading or by the declarations; nothing is left to the computation. | Ticket | No |

## Tempting readings, tried as mutated references

All pass the public examples, except where noted. "Caught" means that a rule of `checks.md` stops it.

| Reading | Hidden tests that notice | Caught by a rule? |
|---|---|---|
| the reduction is a percentage of the day's own rate | 5 wrong | no |
| the allowance goes below zero | 2 | yes, E2 |
| the reductions of a day are rounded together | 2 wrong | no |
| the local cap is for each receipt | 3 | yes, E6 |
| the local cap is for the whole trip | 3 wrong | no |
| approval by what is paid | 5 wrong | no |
| approval counts the allowances | 2 wrong | no |
| late receipts do not count for the approval | 2 wrong | no |
| a cut hotel receipt needs no approval | 3 wrong | no |
| a late hotel receipt above its cap needs none | 1 wrong | no |
| a cut hotel receipt means `manager` even above the director limit | 3 wrong | no |
| reaching the manager limit needs approval | 1 wrong | no |
| 90 days is already late | 2 wrong | no |
| late is counted from the end of the trip | 4 wrong | no |
| tickets are never late | 3 wrong | no |
| a one-day trip gets two partial days, or a full one | 1 wrong; public example 2 shows it too | no |
