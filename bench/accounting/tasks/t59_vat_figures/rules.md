# t59 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A document is in the return when its deciding day lies in the period; all others, earlier or later, are listed as left out. | Ticket ("Documents of earlier or later periods are listed as left out and count nowhere") | No |
| R2 | Deciding day: our invoice: the supply; a supplier's invoice: the later of supply and receipt; any credit note: its own day. | Ticket ("the later of the two days decides") | No |
| R3 | Output tax per rate: base = invoices - credit notes - relief, cut once to whole euros toward zero; tax = base x rate, half away from zero. | Ticket ("Only this total is cut to whole euros: the cents are dropped, also when it is negative") | No |
| R4 | Input tax: the printed VAT of suppliers' invoices less that of their credit notes. | Ticket ("the VAT exactly as printed on the suppliers' invoices, less that on their credit notes") | No |
| R5 | A bad debt is relieved when written off by the last day of the period and due six calendar months before it; its net amount, rounded for each, lowers the base of its rate. | Ticket ("the last day of the period is at least six months after the due date"; until the blind check it said "that day") | Mild: calendar months, settled by "six months after 31 December is 30 June". |
| R6 | The sum of all corrections is added; its absolute value may reach the limit, not pass it. | Ticket ("For the limit all corrections are taken together, owed against overpaid") | No |
| R7 | One line for each rate in force in the order given, also with 0.00. | Ticket ("also when nothing was sold at it") | No |

The data rules (section "What must be refused") are in the declarations or in the typed reading; `checks.md` pairs the declared ones.

## Tempting wrong readings

Each one is a changed `ref.py` in `parity.py` (MUTANTS). "Stopped by a check": a rule about the result (`checks.md`) stops the
program. "Wrong": a wrong result that no check sees. "Refused": a good request refused by the program itself.

| Reading | Settled by the ticket | Hidden tests it fails | Do the checks catch it? | Does a public example show it? |
|---|---|---|---|---|
| our invoices go by the day on them | "the day of the supply, whatever the invoice says" | 3 wrong | no | no |
| suppliers' invoices go by the supply | "the later of the two days decides" | 3 wrong | no | no |
| suppliers' invoices go by the receipt | "the later of the two days decides" | 1 wrong | no | no |
| credit notes go by the supply | "the day we issued them, whenever the supply was" | 3 wrong | no | no |
| documents of earlier periods are caught up | "Documents of earlier or later periods are listed as left out" | 3 wrong | no | no |
| each document is cut to whole euros | "Only this total is cut to whole euros" | 2 wrong | no | no |
| a negative base is rounded down | "-120.70 becomes -120" | 2 wrong | no | no |
| the tax on sales is the printed VAT | "not taken from the invoices" | 10 wrong | no | yes |
| the input tax is worked out from the net | "exactly as printed on the suppliers' invoices" | 1 wrong | no | no |
| the bad debt is relieved with its VAT | "the relief is the net amount in it" | 6 wrong | no | no |
| the bad debts are rounded together | "rounded commercially to the cent for each debt" | 1 wrong | no | no |
| six months count from the write-off | "at least six months after the due date" | 6 wrong | no | no |
| any write-off before the end is relieved | "at least six months after the due date" | 4 wrong | no | no |
| only write-offs of this period are relieved | "written off by the last day of the period" | 2 wrong | no | no |
| six months are 183 days | "six months after 31 December is 30 June" | 3 wrong | no | no |
| the limit is for each correction | "For the limit all corrections are taken together" | 2 refused, 1 wrong | no | no |
| the limit is for owed corrections alone | "more than the limit, owed or overpaid" | 1 wrong | no | no |
| corrections are taken off | "plus the corrections" | 3 stopped by a check | yes | yes |
| the tax is rounded half to even | "rounded commercially to the cent" | 2 wrong | no | no |
