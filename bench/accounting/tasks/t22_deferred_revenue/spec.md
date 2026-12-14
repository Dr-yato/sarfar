# Ticket GL-164: Release deferred revenue on prepaid subscriptions

**From:** Revenue Accounting

Our customers pay their subscriptions up front, for a service period of anything from a few weeks to a few years. We may only recognise the revenue as we deliver the service, so the invoice goes to deferred revenue and we release part of it at each month end. Today we do this in a spreadsheet. Please have the system produce the release schedule for one invoice.

The service period runs from the start date to the end date, and both days are included. We recognise revenue by days: each calendar month gets the share of the invoice for the days of the service period that fall in it, so a 31-day month gets a little more than a 30-day month, and a part month only gets its own days. Round each month's share commercially to the cent. The months must add up exactly to the invoice, so the last month does not get its own rounded share but what is left after the earlier months.

Sometimes a customer cancels early. We then agree a last service day: the customer is served up to and including that day, and we refund the unused days of the service period pro rata, also rounded commercially to the cent. Our revenue is then the invoice less the refund. The months before the month of the last service day are already closed and keep their normal share; the month of the last service day gets what is left of the revenue, and later months get nothing.

Return the schedule: every month with its revenue, in calendar order, as `YYYY-MM`; then the refund, which is 0.00 if the customer did not cancel. The invoice amount is net of VAT, in EUR.

## Examples
Example 1. Invoice 1,200.00 for 2025-01-01 to 2025-03-31 (90 days); not cancelled.

Result: 2025-01 413.33; 2025-02 373.33; 2025-03 413.34; refund 0.00.

Example 2. Invoice 600.00 for 2025-04-01 to 2025-09-30 (183 days); cancelled with last service day 2025-05-20.

Result: 2025-04 98.36; 2025-05 65.57; refund 436.07 (133 unused days). The revenue is 163.93.
