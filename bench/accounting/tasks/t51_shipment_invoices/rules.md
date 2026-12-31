# t51 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Goods of a shipment line = worth(quantity invoiced so far + this) − worth(quantity invoiced so far); worth = quantity × price × (100 − discount) / 100, rounded half away from zero once. | Ticket ("the worth of everything invoiced on that line so far, this shipment included, less what earlier invoices have billed on it"; "once, at the end") | No |
| R2 | The whole freight is on the first invoice issued, and on no other. | Ticket ("charged once, in full, on the first invoice"; "the freight goes on the first invoice we do issue") | No |
| R3 | An invoice uses min(prepayment left, its goods); freight is never covered. | Ticket ("never set against freight ... as much as is left, up to its goods") | No |
| R4 | Shipments are examined by date; the same day in the order of the request. | Ticket | No: the ticket settles the tie. |
| R5 | Issued when balance + to pay ≤ limit, or to pay is 0, whatever the balance. | Ticket ("reaching the limit exactly is fine", "always issued") | No |
| R6 | A held shipment changes nothing: no freight, prepayment, quantity, or balance; the next one is examined. | Ticket ("holds up nothing but itself ...") | No |
| R7 | Refused by the program: over all shipments, held ones included, more of a line than ordered. | Ticket ("held ones included") | No |
| R8 | Refused by the declarations: the other rules of "What must be refused". | Ticket | No |

## Tempting readings, tried as mutated references

All pass the public examples, except where noted. "Caught" means that a rule of `checks.md` stops it.

| Reading | Hidden tests that notice | Caught by a rule? |
|---|---|---|
| each delivery rounded by itself | 4 wrong | no |
| quantities of a held shipment count as invoiced | 1 wrong | no |
| the freight stays with the first shipment, held or not | 2 wrong | no (E7 allows less freight) |
| a held shipment uses up prepayment | 3 | yes, E9 |
| held when the limit is reached exactly | 2 wrong | no |
| held over the limit although nothing is to pay | 1 wrong | no |
| the order of the list instead of the dates | 1 wrong, 3 caught | mostly, E3 |
| the same day by shipment number | 1 wrong | no |
| stop at the first held shipment | 7 wrong | no |
| the unit price less discount is rounded first | 5 wrong | no |
| banker's rounding | 2 wrong | no |
| the prepayment also covers freight | 5 wrong; public example 1 shows it too | no |
| over-shipment is not refused | 1 wrong; public example 3 shows it too | partly, E6 |
