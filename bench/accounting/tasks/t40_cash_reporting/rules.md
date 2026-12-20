# t40 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A deposit at or above the threshold (exactly the threshold included) is a `SINGLE` report with just that deposit, dated on it. | Ticket ("at or above") | No |
| R2 | Smaller deposits are reported only when their total reaches the threshold (exactly the threshold included). | Ticket ("reach the threshold") | No |
| R3 | When a smaller deposit comes in, the group is every not-yet-reported smaller deposit of the same customer in its window, itself included. If the group's total reaches the threshold, the whole group is one `LINKED` report, dated on the new deposit, with the ids in the order made. | Ticket | No |
| R4 | The window is `window_days` calendar days ending on the new deposit's day: a deposit counts when it is fewer than `window_days` days earlier. With 7 days, the 1st and the 7th are linked; the 1st and the 8th are not. A 1-day window links same-day deposits only. | Ticket ("with a 7-day window, a deposit on the 10th looks back to deposits made on the 4th") | Mild. Without the ticket's example, "within 7 days" could also mean up to 7 days between. The example settles it; two tests sit on the edge. |
| R5 | The window slides with each deposit: older deposits drop out, and a chain of deposits each close to the one before is not linked as a whole. | Ticket (the window "ends on the day of the new deposit") | No |
| R6 | A deposit is in at most one report. A `SINGLE` deposit never counts towards a `LINKED` report, and deposits in a `LINKED` report never count again. | Ticket ("reported only once"; smaller deposits are added up) | No |
| R7 | Only deposits of the same customer are added together. | Ticket | No |
| R8 | Days are calendar days, so 29 February counts. | Standard practice | No |
| R9 | Same-day deposits are taken in the order given. | Ticket | No |
| R10 | Reports are returned in the order they arise, which is the order of the deposits that caused them. | Ticket | No |
