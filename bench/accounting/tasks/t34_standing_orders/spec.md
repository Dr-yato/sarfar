# Ticket TR-91: Which standing orders will run, and will the account cover them?

**From:** Treasury, Cash Management

We keep some forty standing orders on our payments account: rents, leases, insurance premiums, loan instalments. For the liquidity plan we need a list of what the bank will run in a given period, and whether the money will be there. Please build it. These are our bank's rules:

- An order is monthly or quarterly. It is due on the same day of the month as its first due date. In a month that does not have that day it is due on the last day of that month, and after that it is back on its usual day.
- When the due date is a Saturday or a Sunday, the bank runs the order on the following Monday. Ignore public holidays.
- Some orders have a last date. After that date the order is not due any more. What counts is the due date: an order that is due for the last time on a weekend still runs on the Monday, even when that Monday is after the last date.
- The list covers what the bank actually runs in the period, the first and the last day included. So an order due on the weekend just before the period starts belongs to it, and an order due on a weekend at the very end of the period does not.
- The account has no overdraft. The bank runs an order only when the balance covers the whole amount. Otherwise it skips that execution: there is no part payment and no second try later. The order itself stays in place and is due again on its next date.
- We also give you the incoming payments we expect, with their booking day. Money that comes in on a day is there for the orders of that day.
- Orders that run on the same day are run in the order of the list we give you.

All amounts are in EUR.

Return every execution in the period, in the order the bank runs them: the day, the number of the order, the amount, and `EXECUTED` or `SKIPPED`. Then the total executed, the total skipped, and the balance at the end of the period.

## Examples
Example 1. Period 2025-07-01 to 2025-09-30, opening balance 10,000.00, no incoming payments.
- order 1: 1,850.00 monthly, first due 2023-06-05, no last date
- order 2: 420.00 quarterly, first due 2024-02-20, no last date

Result:
- 2025-07-07: order 1, 1,850.00, EXECUTED (5 July is a Saturday)
- 2025-08-05: order 1, 1,850.00, EXECUTED
- 2025-08-20: order 2, 420.00, EXECUTED
- 2025-09-05: order 1, 1,850.00, EXECUTED

Total executed 5,970.00, total skipped 0.00, balance 4,030.00.

Example 2. Period 2025-10-01 to 2025-12-31, opening balance 2,000.00. Incoming: 1,400.00 on 2025-12-03.
- order 7: 900.00 monthly, first due 2025-02-10, no last date
- order 8: 1,500.00 quarterly, first due 2024-08-27, no last date

Result:
- 2025-10-10: order 7, 900.00, EXECUTED
- 2025-11-10: order 7, 900.00, EXECUTED
- 2025-11-27: order 8, 1,500.00, SKIPPED (only 200.00 on the account)
- 2025-12-10: order 7, 900.00, EXECUTED

Total executed 2,700.00, total skipped 1,500.00, balance 700.00.
