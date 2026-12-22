# t47 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Days overdue = calendar days from the due date to the run date (run − due). | Ticket ("the calendar days from its due date to the date of the run") | No |
| R2 | The level by days is the highest level whose `days` ≤ days overdue ("from N days": exactly N reaches it). Below level 1's days (including 0 days and items not yet due) the item is not dunned. | Ticket ("from how many days overdue an item reaches it", "Items that have not reached level 1 are not dunned") | No |
| R3 | New level = min(level by days, last level + 1). An item that stays at its last level is dunned again at it; at the highest level it stays there. | Ticket ("goes up at most one level per run ... dunned again at that level") | No |
| R4 | An item with a last dunning date is dunned only when run date − last dunned ≥ interval days (exactly the interval is enough); otherwise it is left off. | Ticket ("only when at least the procedure's interval in days has passed") | No |
| R5 | Blocked items are never dunned and play no part in the notice (not its level, not its totals). | Ticket | No |
| R6 | Open amount = amount − paid; an item whose open amount is below the minimum is not dunned; exactly the minimum is dunned. | Ticket ("whose open amount (the amount less what has already been paid on it) is below the procedure's minimum") | No |
| R7 | Notice items: by due date, oldest first; same due date in the order of the extract (stable). | Ticket | No |
| R8 | Notice level = highest new level of the items on it; the charge is that level's charge, once per notice. | Ticket ("we charge the charge of that level once per notice") | No |
| R9 | Nothing dunned: level 0, no items, open total, charge and total 0.00. | Ticket | No |
| R10 | Calendar days, so leap years count. | Standard practice | No |
| R11 | The tax id is returned as `****` and its last four characters. | Ticket | No |
