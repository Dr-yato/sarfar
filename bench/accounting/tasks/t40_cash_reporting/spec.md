# Ticket AML-57: Report large cash deposits, including deposits split up to stay under the limit

**From:** Financial Crime Compliance

The law requires us to report cash deposits at or above a threshold to the financial intelligence unit. Today the branches flag them by hand, and we keep missing customers who split one large sum into several smaller deposits over a few days. Please build the check that produces the reports from the day's cash deposit list.

- A cash deposit at or above the threshold is reported on its own.
- Smaller deposits are reported when a customer's deposits within a short window together reach the threshold. The window is a number of calendar days that ends on the day of the new deposit: with a 7-day window, a deposit on the 10th looks back to deposits made on the 4th. So check each smaller deposit when it comes in. Add it to the same customer's smaller deposits in its window that have not been reported yet. If together they reach the threshold, report all of them together.
- A deposit is reported only once. Once it is in a report, it does not count again towards a later one.

The threshold and the window length are set by Compliance and passed in. The deposit list is in the order the deposits were made: by date, and same-day deposits in the order given. All amounts are in EUR.

Return the reports in the order they arise. For each report: `SINGLE` or `LINKED`, the customer, the date of the deposit that caused the report, the total of the deposits in it, and the deposit ids in the order they were made.

## Examples
Example 1. Threshold 10,000.00, window 7 days.
- D1, anna, 2025-03-03, 4,000.00
- D2, anna, 2025-03-05, 3,500.00
- D3, ben, 2025-03-05, 12,000.00
- D4, anna, 2025-03-08, 3,000.00

Result: SINGLE ben 2025-03-05 12,000.00 [D3]; LINKED anna 2025-03-08 10,500.00 [D1, D2, D4].

Example 2. Threshold 15,000.00, window 10 days.
- D1, carl, 2025-06-02, 8,000.00
- D2, carl, 2025-06-04, 8,000.00
- D3, carl, 2025-06-06, 8,000.00

Result: LINKED carl 2025-06-04 16,000.00 [D1, D2]. D3 is not reported: on its own it stays below the threshold.
