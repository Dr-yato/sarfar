# t41 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Only receipts and invoices dated on or before the period end count; later ones are ignored, including a final invoice. | Ticket ("up to and including the last day of the period ... dated later belong to the next period") | No |
| R2 | Received quantity and invoiced quantity are signed sums: a return lowers the received quantity, a credit note lowers the invoiced quantity. | Ticket ("a return ... negative quantity, a credit note ... negative quantity") | No |
| R3 | Quantity to accrue = received − invoiced; zero or less means nothing is accrued and the line is not listed; it never offsets another line. | Ticket ("as much as was received, or more, there is nothing to accrue") | No |
| R4 | An invoice posted after the period end does not reduce the accrual (the cost belongs to the period of receipt). | Ticket (R1 wording, "even when they are already in the system") | No |
| R5 | A final invoice posted in the period stops the accrual for its line, whatever is still uninvoiced. | Ticket ("an invoice of the period is marked as the supplier's final invoice ... accrue nothing more") | No |
| R6 | Line value = quantity to accrue × order price / price unit, rounded half away from zero to the cent once per line, on the difference (not received value − invoiced value). Invoice amounts are not used. | Ticket ("value the quantity to accrue at the order price, never at the prices on the invoices", "Round each line's accrual commercially to the cent") | Mild: commercial rounding is half away from zero. |
| R7 | Accrual entry: one debit per expense account, the sum of its rounded lines, accounts in ascending order; then one credit on the accrual account for the total. | Ticket | No |
| R8 | Accrual dated the period end; reversal dated the next calendar day, same lines in the same order, sides swapped. | Ticket ("first day of the next period") | No |
| R9 | Nothing to accrue: `accrued` is empty and both entries keep their dates with no lines. | Ticket ("both entries have no lines") | No |
