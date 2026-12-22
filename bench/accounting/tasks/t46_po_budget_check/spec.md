# Ticket CO-46: Budget check before a purchase order is released

**From:** Controlling

Before a purchase order is released, purchasing must check it against the budgets. Please build the check that the ERP calls with the order.

Each line of the order is charged to a cost centre and an account group. Its amount is quantity × unit price less the line discount in percent, rounded commercially to the cent. The line uses the budget of that cost centre and account group for the year in which the goods are delivered (the line's delivery date), because that is when the cost falls. The document carries the budgets we have; a cost centre and account group can have a budget for one year and none for the next.

What is still available on a budget is the budget less what has already been spent and less what other open orders have already committed. Lines of this order that are charged to the same budget use it up one after the other, in the order of the lines: a line is checked together with the lines before it on that budget, whatever their own status.

- If the line still fits into the budget, its status is `ok`.
- We accept going over a budget by up to the tolerance of the document, a percentage of that year's budget, rounded commercially to the cent. A line that goes over the budget but stays within the tolerance is `tolerance`: the order can go out once the cost centre manager has approved it.
- A line that goes beyond the tolerance is `over`.
- A line for which there is no budget is `no budget`.

The order is `released` when every line is `ok`, `approval` when some line is `tolerance` and none is `over` or `no budget`, and `blocked` otherwise.

Return, for each line in the order of the document, its line number, its amount, what was available on its budget before this line (after the earlier lines of this order on the same budget; it can be negative, and it is null when there is no budget), and its status. Then the total amount of the order and the order's status. All amounts are in EUR.

## Examples
Example 1. Order 4500001234 of 2026-03-10, tolerance 5%.
- line 10: cost centre 4100, account group IT-HW, delivery 2026-04-15, 4 × 850.00, no discount: 3,400.00
- line 20: cost centre 4100, account group OFFICE, delivery 2026-03-20, 10 × 12.50, 10% discount: 112.50

Budgets for 2026: 4100 / IT-HW 20,000.00, spent 12,000.00, committed 3,000.00, so 5,000.00 available; 4100 / OFFICE 2,000.00, spent 1,800.00, committed 50.00, so 150.00 available.
Result: line 10 3,400.00, available 5,000.00, `ok`; line 20 112.50, available 150.00, `ok`. Total 3,512.50, order `released`.

Example 2. Order 4500001300 of 2026-05-04, tolerance 5%.
- line 10: cost centre 5200, account group SERVICES, delivery 2026-06-30, 1 × 650.00, no discount: 650.00

Budget for 2026: 5200 / SERVICES 10,000.00, spent 9,000.00, committed 600.00, so 400.00 available.
Result: line 10 650.00, available 400.00, `tolerance` (the budget is exceeded by 250.00, within the 500.00 that 5% allows). Total 650.00, order `approval`.
