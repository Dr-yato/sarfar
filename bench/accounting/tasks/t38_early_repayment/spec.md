# Ticket LS-118: Payoff quotes for fixed-rate loans repaid early

**From:** Loan Servicing

More and more customers want to pay off their fixed-rate consumer loan before the end of the term, and today we work out every payoff quote by hand. Please have the system produce the figures for the quote. The customer pays the quote in one amount on the repayment day.

The quote is made up of:

1. **The balance** still owed after the last instalment the customer paid.
2. **Interest** on that balance from the date of the last instalment up to the repayment day, at the contract rate. Our loan contracts count interest days 30E/360: every month has 30 days, and a 31st counts as the 30th.
3. **Compensation for early repayment.** Our contracts allow free special repayments up to a fixed amount each calendar year. Whatever the customer has not used yet of this year's free amount can be repaid without compensation, so we charge compensation only on the part of the balance above it. On that part we charge the most the law allows: 1% if more than one year is left between the repayment day and the agreed end of the term, and 0.5% if one year or less is left. By law it may never be more than the interest the customer would still have paid on that part from the repayment day to the end of the term; work that out at the contract rate and count the days as for the interest.

Round the interest and the compensation commercially to the cent. All amounts are in EUR.

Reject a request when the repayment day is before the last instalment, or is not before the end of the term (that is not an early repayment).

Return the interest, the compensation, and the total to pay: balance plus interest plus compensation.

## Examples
Example 1. Balance 20,000.00 at 4.5% a year; last instalment 2025-03-15; repayment day 2025-05-20; end of term 2028-03-15; no free amount left.

Result: interest 162.50 (65 days); compensation 200.00 (1%); total 20,362.50.

Example 2. Balance 8,000.00 at 3.9% a year; last instalment 2025-06-01; repayment day 2025-06-11; end of term 2026-02-01; free amount left 2,000.00.

Result: interest 8.67 (10 days); compensation 30.00 (0.5% of 6,000.00); total 8,038.67.
