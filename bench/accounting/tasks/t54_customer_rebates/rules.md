# t54 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Turnover = invoices dated in the year and on or after the day of joining, each less all returns that name it, whatever the date of the return. | Ticket ("A return belongs to the invoice it names and counts with it, whatever its own date") | No |
| R2 | Tier rebate: each percentage on the part of the turnover between its start and the next; the exact sum rounded half away from zero once. | Ticket ("only to the part of the turnover above its start", "once, at the end") | No |
| R3 | Rebate = max(tier rebate, minimum) when the turnover is above zero, else 0. Joined in the year: minimum × (13 − month) / 12, rounded half away from zero. | Ticket | No |
| R4 | Rebate − paid on account is to pay when positive, else carried forward as a positive amount. The minimum is compared before. | Ticket ("after the comparison with the minimum") | No |
| R5 | One row for each customer, in the order of the request, also without documents; two totals. | Ticket | No |
| R6 | Refused by the program: returns that together are more than their invoice, for every invoice of the request. | Ticket ("also when the document does not count for the year") | No |
| R7 | Refused by the declarations: the other rules of "What must be refused". | Ticket | No |

## Tempting readings, tried as mutated references

All pass the public examples, except where noted. "Caught" means that a rule of `checks.md` stops it.

| Reading | Hidden tests that notice | Caught by a rule? |
|---|---|---|
| returns count by their own date | 4 wrong | no |
| returns dated outside the year are ignored | 4 wrong | no |
| each tier is rounded | 1 wrong | no |
| the guaranteed minimum also without turnover | 3 wrong | no |
| the minimum is not reduced after joining in the year | 2 wrong | no |
| the month of joining is not counted | 2 wrong | no |
| turnover before the day of joining counts | 3 wrong | no |
| an invoice on the day of joining does not count | 3 wrong | no |
| the payment on account is taken off before the minimum | 4 | yes, E7 or E8 |
| the excess is lost, or asked back as a negative amount | 4 | yes, E8 and E2 |
| rows in order of the customer number | 3 | yes, E1 |
| over-returns are looked for only in the year | 1 wrong | no |
| banker's rounding | 2 wrong | no |
| the percentage reached applies to the whole turnover | 13 wrong; public examples 1 and 2 show it too | no |
| the minimum is reduced for customers of earlier years too | 3 wrong; public example 2 shows it too | no |
| the minimum is added to the tier rebate | 1 wrong, 3 caught; public example 2 shows it too | mostly, E6 |
