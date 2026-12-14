# Ticket AR-405: Monthly instalment plans for large invoices

**From:** Credit Control

Customers with large invoices can ask to pay in monthly instalments. Credit Control agrees the plan with the customer, and so far we have typed the schedule into the ledger by hand. Please add a function that draws up the schedule for us:

- The plan is agreed on a start date. If the customer makes a down payment, it is a percentage of the invoice total, rounded commercially to the cent, and it is due on the start date.
- The rest is paid in equal monthly instalments of whole cents. Round the instalment down to the cent and put any cents left over on the first instalment, so the customer has one slightly larger first payment and then equal ones.
- The first instalment is due one month after the start date, and the next ones every month after that, always on the same day of the month as the start date. When a month doesn't have that day (the 31st in April, say), the instalment is due on the last day of that month, and the month after goes back to the usual day.
- We offer plans of 1 to 60 monthly instalments, and only when every monthly instalment comes to at least 25.00. Reject any other plan.

Return the schedule: one line per payment with its due date and amount, in date order, starting with the down payment if there is one. All amounts are in EUR, and dates are written `YYYY-MM-DD`.

## Examples
Example 1. Total 1,000.00, start 2025-03-15, 3 instalments, no down payment.

Result: 2025-04-15 333.34; 2025-05-15 333.33; 2025-06-15 333.33.

Example 2. Total 2,400.00, start 2025-01-10, 4 instalments, 10% down payment.

Result: 2025-01-10 240.00; 2025-02-10 540.00; 2025-03-10 540.00; 2025-04-10 540.00; 2025-05-10 540.00.
