# t17 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Percent limit: the invoiced unit price may be at most `tolerance_pct` percent above the PO price. The comparison is exact; the limit is not rounded to the cent. | Ticket ("at most a set percentage above the PO price") | No. A limit price rounded to the cent would let 10.19 on 9.99 pass at 2%, which is 2.002%. |
| R2 | Amount limit: (invoiced price − PO price) × invoiced quantity may be at most `tolerance_abs`. Both limits must hold, so the stricter one decides. | Ticket ("a line has to keep within both of them"; "the price difference times the invoiced quantity") | No. It is the invoiced quantity even when fewer pieces are open; one test depends on this and the ticket says it in words. |
| R3 | A line exactly on a limit is accepted. | Ticket ("exactly on a limit is still accepted") | No |
| R4 | A price below the PO price is never a price problem. | Ticket | No |
| R5 | Open quantity = received − invoiced before. Billing more than the open quantity is a quantity problem; billing exactly the open quantity is not. | Ticket | No |
| R6 | When several invoice lines bill the same PO line, each line, from top to bottom, takes its quantity out of what is still open (never below zero), also when the line is held for its price. | Ticket ("every line takes its quantity out of what is still open on its PO line, whether or not the line is held for its price") | Mild. Without the ticket's words a held line could be read as not using the goods. One test depends on it. |
| R7 | A line with only a quantity problem is approved for the open quantity × the invoiced price. That can be 0.00, and never a negative amount. | Ticket | No |
| R8 | A line with a price problem gets 0.00. Its status is `PRICE`, or `BOTH` when it also has a quantity problem. | Ticket | No |
| R9 | An OK line is approved for quantity × invoiced price. | Ticket | No |
| R10 | Invoice: `PAY` when every line is OK; `HOLD` when the approved total is 0.00; otherwise `PARTIAL`, also when no line is OK but a quantity line is approved in part. | Ticket ("HOLD if nothing at all is approved, otherwise PARTIAL") | No |
| R11 | The two limits are inputs; 2% and €10.00 are only the present values. | Ticket | No |
