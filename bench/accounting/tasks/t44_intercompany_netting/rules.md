# t44 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | An item is netted when its due date is on or before the settlement date; later items are ignored. | Ticket ("due on or before the settlement date") | No |
| R2 | The netted amount is amount − paid; an item whose open amount is zero is ignored entirely (not in the figures, not counted). | Ticket ("the amount less what has already been paid", "already paid in full is not part of the netting") | No |
| R3 | A credit note (negative amount) adds its negative open amount to the creditor's receivables and the debtor's payables; these can go below zero. | Ticket ("reduces what the debtor owes the creditor ... credit notes included, so either can come out below zero") | No (the second sentence was added so that the columns are settled, not only the net). |
| R4 | Disputed items are ignored. | Ticket | No |
| R5 | An item is netted only when both creditor and debtor take part; otherwise it is ignored. | Ticket ("such a company on either side") | No |
| R6 | One position per participating company, in ascending company code, the centre and companies with nothing to net included: receivables, payables, net = receivables − payables. | Ticket ("List every company that takes part, also one with nothing to net") | No |
| R7 | Settlements: a negative net pays −net to the centre; a positive net is paid by the centre; zero nets and the centre's own position give no payment. | Ticket | No |
| R8 | Settlements are ordered by the code of the company that is not the centre, payers and payees mixed; paid in and paid out are the sums of the two directions, and differ when the centre has items of its own. | Ticket ("in order of the company code of the company that pays the netting centre or is paid by it") | No |
| R9 | `netted_items` counts the items that pass R1, R2, R4 and R5. | Ticket ("the number of items netted") | No |
