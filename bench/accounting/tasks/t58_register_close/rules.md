# t58 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A voided receipt counts nowhere (its number still counts for the rule on numbers given twice, and its tip for the rule on tips). | Ticket ("A voided receipt counts nowhere ... voided receipts included") | No |
| R2 | Cash receipts: sales and tip together to the nearest 5 cents, per receipt, refunds too; card and voucher exact. The rounding is reported apart. | Ticket ("sales and tip together, is rounded to the nearest 5 cents, for each receipt on its own") | No |
| R3 | All tips, also those by card, leave the drawer in cash before the count. | Ticket ("The staff get all tips of the day in cash out of the drawer before it is counted, the tips paid by card too") | No |
| R4 | Expected: cash = float + cash taken - paid out - all tips; card = sales and tips; voucher = sales. | Ticket ("For cards we expect sales and tips, for vouchers the sales") | No |
| R5 | Each kind on its own: a difference up to and including the limit is posted, above it the request is refused. | Ticket ("too much in one kind does not make up for too little in another") | No |
| R6 | Surplus and shortage are two sums and are not set off. | Ticket ("they are not set off") | No |
| R7 | Deposit: the largest multiple of 5 euros of the counted cash that leaves the target; else 0.00. The rest is the next float. | Ticket ("We go by the cash that was counted") | No |

The data rules (section "What must be refused") are in the declarations or in the typed reading; `checks.md` pairs the declared ones.

## Tempting wrong readings

Each one is a changed `ref.py` in `parity.py` (MUTANTS). "Stopped by a check": a rule about the result (`checks.md`) stops the
program. "Wrong": a wrong result that no check sees. "Refused": a good request refused by the program itself.

| Reading | Settled by the ticket | Hidden tests it fails | Do the checks catch it? | Does a public example show it? |
|---|---|---|---|---|
| tips paid by card stay out of the drawer | "the tips paid by card too" | 3 wrong, 1 refused | no | no |
| no tip is taken out of the drawer | "The staff get all tips of the day in cash out of the drawer" | 4 wrong, 2 refused | no | yes |
| the terminal total has no tips | "The card terminal total includes the tips paid by card" | 3 wrong, 1 refused | no | no |
| the limit is for the sum of the differences | "Each kind is judged alone" | 1 stopped by a check, 1 refused | yes | no |
| the limit is for shortages and surpluses added up | "Each kind is judged alone" | 2 refused | no | no |
| a difference of the limit is refused | "the limit included" | 2 refused | no | no |
| surplus and shortage are set off | "they are not set off" | 2 wrong | no | no |
| the day's cash is rounded and not each receipt | "for each receipt on its own" | 2 wrong | no | no |
| the tip is not part of the rounding | "sales and tip together" | 3 wrong | no | no |
| card receipts are rounded too | "Card and voucher receipts are settled exactly" | 3 wrong | no | no |
| the cash rounding is a difference | "reported on its own, not as a difference" | 6 wrong | no | yes |
| the deposit is taken from the expected cash | "We go by the cash that was counted" | 2 wrong, 4 stopped by a check | in part | no |
| the deposit is not in notes | "in 5-euro notes only" | 10 stopped by a check | yes | yes |
| voided receipts count | "A voided receipt counts nowhere" | 1 wrong, 2 refused | no | no |
| the sales include the tips | "the day's sales without tips and before rounding" | 6 wrong | no | yes |
