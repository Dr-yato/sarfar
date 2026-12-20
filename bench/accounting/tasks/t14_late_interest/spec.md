# Ticket AR-230: Charge interest and the €40 fee on invoices paid late

**From:** Accounts Receivable

Many of our business customers pay late, and so far we have let it go. The law allows us to charge default interest and a flat €40 compensation for each invoice paid late, and management wants us to start doing so. Once a customer has paid their overdue invoices in full, we send them a charges note. Please work out the figures for it:

- Interest runs from the day after the due date up to and including the day the money reaches us.
- We charge the annual interest rate that we pass in with the run. Interest is worked out on the actual number of days over a 365-day year; we use 365 in leap years too.
- Customers often pay in instalments. A part payment reduces the amount that bears interest from the day after it reaches us. Money received on or before the due date reduces it from the start.
- Work out the interest for each invoice in one go and round it once, commercially to the cent. Don't round the interest for the stretches between instalments separately.
- Every invoice that was paid late also gets the flat fee of €40.00, once per invoice.

All amounts are in EUR, and every invoice in the run is paid in full.

Return a line for each invoice, in the order given: the invoice number, the days late (from the due date to the day the invoice was paid in full; 0 if it was paid in full by the due date), the interest, and the fee. Then the total to charge: all interest plus all fees.

## Examples
Example 1. Annual rate 11.27%.
- Invoice 501, 1,000.00, due 2025-03-31; paid 1,000.00 on 2025-04-30.

Result: 501: 30 days late, interest 9.26, fee 40.00. Total 49.26.

Example 2. Annual rate 12.62%.
- Invoice 610, 750.00, due 2024-01-15; paid 750.00 on 2024-02-14.
- Invoice 611, 120.00, due 2024-01-20; paid 120.00 on 2024-01-27.

Result: 610: 30 days late, interest 7.78, fee 40.00. 611: 7 days late, interest 0.29, fee 40.00. Total 88.07.
