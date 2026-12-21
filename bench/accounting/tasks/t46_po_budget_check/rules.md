# t46 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Line amount = quantity × unit price × (100 − discount) / 100, rounded half away from zero to the cent per line; the order total is the sum of the rounded lines. | Ticket ("rounded commercially to the cent") | No |
| R2 | A line uses the budget of its cost centre, its account group and the calendar year of its delivery date (not of the order date). A budget is one combination of all three. | Ticket ("for the year in which the goods are delivered (the line's delivery date)") | No |
| R3 | Available on a budget = budget − spent − committed; it can be negative. | Ticket | No |
| R4 | `ok` when the line amount ≤ what is available before the line (exactly equal is ok). | Ticket ("still fits into the budget") | No |
| R5 | Lines of this order on the same budget are taken one after the other in document order; a line's available is after all earlier lines on that budget, whatever their status (an `over` line uses the budget too). | Ticket ("use it up one after the other ... whatever their own status") | No |
| R6 | Tolerance = budget of the year × tolerance % / 100, rounded half away from zero to the cent. `tolerance` when the line goes over what is available by at most the tolerance (exactly the tolerance included); beyond it `over`. | Ticket ("by up to the tolerance ..., a percentage of that year's budget, rounded commercially to the cent") | Mild: "up to" includes the limit. Two tests sit on the limit (exactly at it, one cent over). |
| R7 | Order: `blocked` when any line is `over` or `no budget`; else `approval` when any line is `tolerance`; else `released`. | Ticket | No |
| R8 | A tolerance of 0% means any amount over what is available is `over`. | Ticket | No |
| R9 | Commercial rounding is half away from zero (250.025 → 250.03, 50.025 → 50.03). | Ticket ("rounded commercially") | Mild |
| R10 | A line without a budget for its cost centre, group and year is `no budget`, with `available` null; it is still in the order total. | Ticket ("it is null when there is no budget") | No |
