# t34 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A monthly order is due every month and a quarterly order every third month, counted from its first due date, on the day of the month of the first due date. | Ticket | No |
| R2 | In a month without that day the order is due on the last day of the month. The next due dates go back to the original day: 31 January, 28 February, 31 March, 30 April. | Ticket ("on the last day of that month, and after that it is back on its usual day") | No |
| R3 | A due date on a Saturday or a Sunday runs on the following Monday, also when that Monday is in the next month. Other days run on the due date. There are no public holidays. | Ticket ("the bank runs the order on the following Monday. Ignore public holidays.") | No. Some banks pull a month-end date back to the Friday; the ticket states this bank's rule. |
| R4 | An order with a last date has its due dates up to and including that date. The last date is compared with the due date, not with the day the bank runs the order. | Ticket ("after that date the order is not due any more", "what counts is the due date") | Mild: a due date that is the last date itself still runs ("after that date"). One test has the last date on a due date. |
| R5 | An execution is in the list when the day the bank runs it is inside the period, first and last day included, wherever its due date lies. | Ticket ("what the bank actually runs in the period, the first and the last day included") | No |
| R6 | An execution runs when the balance is at least the amount (a balance of exactly the amount is enough and leaves 0.00). Otherwise it is skipped in full: nothing is paid, nothing is retried, and the next due date is not changed. | Ticket ("only when the balance covers the whole amount", "no part payment and no second try later") | Mild: "covers" includes a balance equal to the amount. One test has exactly the amount. |
| R7 | An incoming payment is added to the balance before the orders of its booking day are run. | Ticket ("money that comes in on a day is there for the orders of that day") | No |
| R8 | Executions are listed and run by day, and on the same day in the order of the order list (not by order number, amount or due date). After a skip, a later order of the same day still runs when the balance covers it. | Ticket ("orders that run on the same day are run in the order of the list we give you") | No |
| R9 | Total executed and total skipped are the sums of the amounts by status. Closing balance = opening balance + all incoming payments of the period - total executed. | Ticket | No |
| R10 | Dates follow the calendar: a leap year has 29 February. | Standard practice | No |
| R11 | An order has no due date before its first due date. An order whose first due date is after the period has no execution in it. | Ticket ("first due date") | No |
