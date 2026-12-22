# Ticket GL-212: Month-end accruals for goods and services received but not yet invoiced

**From:** Financial Close, Accounts Payable

At every month end we accrue for what our suppliers have delivered but not invoiced yet, so that the cost lands in the month in which we received the goods or the service. On the first day of the next period the accrual is reversed, and the supplier's invoice is booked as usual when it comes. Today a clerk builds both entries by hand from a purchase-order report. Please have the system build them.

You get the last day of the period, our accrual account for goods and services received but not invoiced, and the open purchase-order lines. Each line has its order price, its expense account, its goods receipts (for services, the accepted service entries in hours or days) and the supplier invoices matched to it so far.

- What counts is what was received and invoiced up to and including the last day of the period. Receipts and invoices dated later belong to the next period, even when they are already in the system on the day we run the close.
- A return to the supplier is a receipt with a negative quantity, and a credit note is an invoice with a negative quantity.
- We accrue the quantity received less the quantity invoiced. When a line has been invoiced for as much as was received, or more, there is nothing to accrue for it; Purchasing follows up invoices ahead of delivery on its own.
- When an invoice of the period is marked as the supplier's final invoice for the line, the supplier will bill nothing more for it, and we accrue nothing more for that line.
- We value the quantity to accrue at the order price, never at the prices on the invoices. The order price is for the line's price unit (for example 12.35 per 100 pieces). Round each line's accrual commercially to the cent.

The accrual entry is dated the last day of the period. It debits each expense account with the accruals of its lines, one line per account in order of account number, and then credits the accrual account with the total. The reversal entry is dated the first day of the next period and has the same lines in the same order, with debit and credit swapped. All amounts are in EUR.

Also list every purchase-order line we accrue for, with the quantity and the amount, in the order of the report. Lines with nothing to accrue are not listed. When there is nothing to accrue at all, both entries have no lines.

## Examples
Example 1. Period ending 2026-03-31, accrual account 2190.
- PO 4500001 line 10, expense account 5400, 12.35 per 100 pieces. Received 400 on 2026-03-10; invoice INV-881 of 2026-03-20 for 200 pieces.
- PO 4500002 line 10, expense account 6300, 950.00 per day. Service entry for 3 days accepted on 2026-03-31; no invoice yet.

Result: 4500001/10, 200 pieces, 24.70; 4500002/10, 3 days, 2,850.00. Accrual entry on 2026-03-31: 5400 debit 24.70, 6300 debit 2,850.00, 2190 credit 2,874.70. Reversal entry on 2026-04-01: 5400 credit 24.70, 6300 credit 2,850.00, 2190 debit 2,874.70.

Example 2. Period ending 2026-06-30, accrual account 2190.
- PO 4500107 line 20, expense account 5400, 3.20 per piece. Received 100 on 2026-06-05 and 40 on 2026-07-02; invoice INV-77 of 2026-06-25 for 60 pieces.
- PO 4500111 line 10, expense account 5400, 45.00 per 10 pieces. Received 30 on 2026-06-15; invoice INV-90 of 2026-06-30 for 30 pieces.

Result: 4500107/20, 40 pieces, 128.00 (the receipt of 2 July belongs to July); nothing for 4500111/10, which is fully invoiced. Accrual entry on 2026-06-30: 5400 debit 128.00, 2190 credit 128.00. Reversal entry on 2026-07-01: 5400 credit 128.00, 2190 debit 128.00.
