# t49 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A cost centre's own costs = the sum of its postings dated from `period_from` to `period_to`, both included; other postings are ignored. Negative postings count with their sign. | Ticket ("dated in the period, the first and the last day included … leave those out"; "Postings can be negative") | No |
| R2 | The steps run in the order of `senders`, not in the order of the cost centre list. | Ticket ("lists the service cost centres in the order of the steps") | No |
| R3 | A service cost centre whose step is done receives nothing in later steps; one whose step comes later receives from earlier steps. A sender never receives from itself. | Ticket | No |
| R4 | A cost centre whose figure for the step's key is zero gets nothing and has no allocation line. | Ticket ("A cost centre with none of the key gets nothing"; "one line for each receiver with a figure above zero") | No |
| R5 | A step passes on own costs + everything received in earlier steps (the rounded shares), and the sender's own key figure is not part of the total of the key. | Ticket ("its own costs plus whatever it received in earlier steps"; "spread over the other cost centres") | No |
| R6 | Each share = amount × figure / total of the receivers' figures, rounded commercially to the cent; the difference between the amount and the sum of the rounded shares (positive or negative) goes to the receiver with the largest figure, the first in the cost centre list on a tie. | Ticket | No |
| R7 | Commercial rounding: half away from zero, also for negative amounts. | Ticket ("Round each share commercially") | Mild: commercial rounding is half away from zero. |
| R8 | Allocation lines: step by step, within a step in the order of the cost centre list. | Ticket | No |
| R9 | Result per cost centre, every one in list order: own costs, received, passed on (the full amount of its step, zero for a non-sender), final = own + received − passed on. | Ticket | No |
| R10 | A posting or a step naming a cost centre not in the list: reject. | Ticket | No |
| R11 | A step with no remaining cost centre that has any of its key: reject. | Ticket ("nobody left to pass its costs on to") | No |
