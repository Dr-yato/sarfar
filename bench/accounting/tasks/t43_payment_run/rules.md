# t43 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | An invoice without an open discount is paid in this run when its due date is before the next run date; due on the next run date or later, it waits. Overdue invoices are paid. | Ticket ("waits for the next run when it can still be paid on time then: on or before its due date") | Mild: "on or before its due date" puts a due date equal to the next run date in the next run. Two tests sit on it. |
| R2 | An invoice whose discount is open on the run date (last day ≥ run date) is paid now when the last day of the discount is before the next run date, and waits when it is on or after it. | Ticket ("as long as its discount is still open, on or before the last day of the discount") | Mild, as R1. |
| R3 | A discount whose last day is before the run date is lost: the invoice follows R1 alone and is paid in full. | Ticket ("A discount whose last day was before the run date is lost ... paid in full, in the run before it falls due") | No |
| R4 | Discount = invoice amount × percentage / 100, rounded half away from zero to the cent, per invoice; the payment's discount is the sum. | Ticket ("for each invoice on its own", "rounded commercially") | Mild: commercial rounding is half away from zero. |
| R5 | Every unblocked credit note of a supplier goes into the run at full amount, whatever its due date, with discount 0, and is netted in that supplier's payment. | Ticket ("All open credit notes of a supplier go into the run, whatever their dates, at their full amount") | No |
| R6 | A supplier whose net (invoices paid less discounts plus credit notes) is zero or less gets no payment and does not appear; nothing of theirs is listed and the totals leave them out. | Ticket ("comes to zero or less, we make no payment ... all their items stay open") | No |
| R7 | Blocked items (invoices and credit notes) are ignored. | Ticket ("neither paid nor netted") | No |
| R8 | Payments in ascending supplier number; items inside a payment in the order of the open-item list, credit notes included; totals over the payments made. | Ticket | No |
| R9 | The account is "****" and the last four characters of the IBAN. | Ticket | No |
