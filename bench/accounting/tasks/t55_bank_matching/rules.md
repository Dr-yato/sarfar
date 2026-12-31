# t55 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A line that names an invoice of the request pays the named ones only, by due date; unknown numbers are ignored; the payer does not matter. | Ticket ("no others", "not in the order in which they are named", "whoever pays") | No |
| R2 | Without a known number: the customer's invoice with exactly the line's amount open now, else the customer's open invoices by due date; without a customer nothing. | Ticket | No |
| R3 | What is left over stays unapplied, also when it is small and when the named invoices were settled by an earlier line. | Ticket ("however little it is", "a double payment stays unapplied") | No |
| R4 | After a payment, a rest ≤ min(tolerance amount, percentage of the original amount rounded half away from zero) is written off. | Ticket ("whichever is less", "within the tolerance") | No: "within" includes the tolerance itself; public example 1 is below it, two hidden tests sit on it. |
| R5 | An invoice that gets no money from a line is not written off by it. | Ticket | No |
| R6 | Money out pays nothing, is unapplied as a negative amount, and is not in the total unapplied. | Ticket | No |
| R7 | The same due date: the order of the request. | Ticket | No |
| R8 | Everything under "What must be refused" is refused by reading or by the declarations; nothing is left to the computation. | Ticket | No |

## Tempting readings, tried as mutated references

All pass the public examples, except where noted. "Caught" means that a rule of `checks.md` stops it.

| Reading | Hidden tests that notice | Caught by a rule? |
|---|---|---|
| invoices paid in the order in which they are named | 2 wrong | no |
| the earliest first although one invoice fits exactly | 2 wrong | no |
| the exact amount is compared with the original amount | 1 wrong | no |
| the tolerance is the amount alone | 1 wrong | no |
| the tolerance is the greater of the two | 1 wrong, 2 caught | partly, E9 |
| the percentage is of the open amount | 1 wrong | no |
| the percentage is not rounded, or by banker's rounding | 2 wrong, 1 wrong | no |
| a rest of exactly the tolerance stays open | 3 wrong | no |
| small rests are written off without a payment | 2 | yes, E3 |
| the surplus goes on to the customer's other invoices | 4 wrong | no |
| a double payment is used for other invoices | 2 wrong | no |
| a small surplus is dropped | 2 | yes, E6 |
| only the payer's own invoices can be named | 10 wrong | no |
| an unknown number stops the search by customer | 2 wrong | no |
| ties by invoice number | 1 wrong | no |
| money out is in the total unapplied | 3; public example 1 shows it too | yes, E11 |
