# Ticket CA-77: Period statements for current accounts

**From:** Retail Banking Operations

We are replacing the old program that prints current-account statements. Please produce the statement for one account and one period. The first and the last day both belong to the period.

- The statement lists the entries booked in the period, by booking date. Entries booked on the same day keep the order in which the core system gives them to us. The extract from the core system can also contain entries booked shortly before or after the period. Those are not on this statement (the opening balance already contains the earlier ones).
- After each entry, show the running balance. It starts from the opening balance, which is the booked balance at the end of the day before the period.
- At the end we need four closing figures, as at the end of the last day of the period:
  - **Booked balance.**
  - **Value-dated balance:** the booked balance without the entries whose value date is after the last day of the period. This is the balance we pay or charge interest on.
  - **Open card holds:** card payments that have been authorised but not yet collected by the merchant. A hold counts from the day of the authorisation. On the day the merchant collects the money, the payment is booked as an entry and the hold is gone. If the merchant never collects, the hold stays for seven days after the day of the authorisation and is gone from the eighth day on: a hold authorised on 24 March is still open in the closing figures of 31 March and no longer open in those of 1 April.
  - **Available balance:** what the customer can still spend: the booked balance plus the overdraft limit, less the open card holds. Money paid in can only be spent from its value date, so credits with a value date after the period are taken off as well. Debits reduce the available balance as soon as they are booked.

All amounts are in EUR. Return one line for each entry on the statement: its reference, its amount and the balance after it. Then return the booked balance, the value-dated balance, the open card holds and the available balance.

## Examples
Example 1. Period 2025-03-01 to 2025-03-31. Opening balance 1,000.00, overdraft limit 500.00.
- RENT, booked 2025-03-01, value 2025-03-01, -900.00
- SALARY, booked 2025-03-28, value 2025-03-28, 2,500.00

Card holds: H1, authorised 2025-03-30, 45.00, not collected.

Result: RENT -900.00, balance 100.00; SALARY 2,500.00, balance 2,600.00. Booked balance 2,600.00, value-dated balance 2,600.00, open card holds 45.00, available 3,055.00.

Example 2. Period 2025-04-01 to 2025-04-30. Opening balance -200.00, overdraft limit 1,000.00.
- CARD-881, booked 2025-04-02, value 2025-04-01, -35.00
- TRANSFER, booked 2025-04-15, value 2025-04-15, 300.00

Card holds: H7, authorised 2025-04-10, 60.00, collected 2025-04-12.

Result: CARD-881 -35.00, balance -235.00; TRANSFER 300.00, balance 65.00. Booked balance 65.00, value-dated balance 65.00, open card holds 0.00, available 1,065.00.
