# t23 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | An invoice number in a reference is recognised in any letter case, and only as a whole word: `INV-1043` does not name `INV-104`. | Ticket ("in upper or lower case", "The number has to be there in full") | No |
| R2 | A reference naming several open invoices settles them together against their total. The invoices are listed in the order of the open-items list. | Ticket | No |
| R3 | A reference payment settles when 0 ≤ total − received ≤ 15.00; the difference is booked as bank charges on that line. Exactly 15.00 short is accepted. | Ticket ("less than their total by at most 15.00") | Mild: "at most" includes 15.00. One test sits on it. |
| R4 | A payment whose reference names an invoice number but does not settle (an invoice not open or unknown, shortfall over 15.00, overpayment) stays unmatched and is never matched by amount. | Ticket ("In every other case … leave the payment for us. Do not try to match it by amount") | No |
| R5 | All reference payments are matched before any payment is matched by amount. | Ticket ("First go through all the payments whose reference contains …", "Then go through the payments with no invoice number") | No |
| R6 | A payment without an invoice number settles an invoice only when exactly one still-open invoice has exactly the received amount. No bank-charge allowance by amount. | Ticket | No |
| R7 | An invoice is settled at most once; a second payment naming it finds it no longer open. | Ticket ("An invoice can only be settled once") | No |
| R8 | Total charges = sum of the charges of all lines; still-open invoices are listed in the order of the open-items list. | Ticket | No |
