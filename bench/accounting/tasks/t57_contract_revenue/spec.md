# Ticket RV-342: Revenue of service contracts that change or end early

**From:** Revenue Accounting

We bill service contracts in advance and earn the price day by day. The ones that are changed part way, and perhaps cancelled later, are what we keep getting wrong. For one contract we need a schedule by calendar month that we can post from.

You get the contract number, first and last day, the price, the changes in order of time, and the cancellation, if any.

- The price is earned evenly over the calendar days of the contract, the first and the last day included.
- To keep cents from getting lost, we round what has been earned from the first day up to a given day, commercially to the cent, and not single months. The revenue of a period is the difference between two such figures.
- A change has a first day, an amount added to the price (negative when the customer reduces the scope), and a new last day, earlier or later than before or the same. What was earned up to the day before the change stays as it was posted; we never restate it. The rest of the price, plus the amount added, is earned evenly from the first day of the change to the new last day. From there the rounding rule starts afresh, with that rest as the price.
- The price is billed on the first day of the contract; the amount of a change is billed, or credited, on the first day of the change. A change that starts in a later month is not yet in the deferred amount.
- A cancellation has a last day of service, which is still earned. Of what is then not earned, the customer gets back the agreed percentage, rounded commercially to the cent. We keep the rest as a cancellation fee: income of the month of the last day of service, shown apart from the revenue.

The schedule has one line for each calendar month from the first day to the last day of service, months in which only part of the days fall included, and none after that. The deferred amount of a line is what was billed up to the end of that month and is neither earned, nor kept as a fee, nor given back. The refund and the totals of revenue and fees come last.

## What must be refused

The whole request is refused, without a schedule, when

- a change takes away more than what is not yet earned on its first day (exactly that is in order: the remaining days earn nothing);
- the contract ends before it starts, or its price is not above zero;
- a change does not start after the first day of the contract and after the change before it, starts after the last day that applied until then, or starts after its own new last day;
- the last day of service is before the first day of the last change (or of the contract, without changes) or after the last day then agreed;
- the refund percentage is not from 0 to 100;
- the data is bad: an amount or a decimal number that is not written as a string (a plain JSON number is refused), an amount finer than a cent, a currency other than EUR, an unknown field, a key written twice, a missing field (only the cancellation may be left out, or null), or a value of the wrong kind, such as a day that does not exist.

## Examples
Example 1. Contract from 2026-01-01 to 2026-03-31, 90 days, price 1,000.00, no change.
- January: earned to date 344.44, revenue 344.44, deferred 655.56.
- February: earned to date 655.56, revenue 311.12, deferred 344.44.
- March: revenue 344.44, deferred 0.00.

Example 2. Contract from 2026-04-01 to 2026-06-30, 91 days, price 910.00, cancelled with 2026-05-10 as the last day of service and a refund of 50%.
- April: revenue 300.00, deferred 610.00.
- May: revenue 100.00. Of the 510.00 not earned, 255.00 go back and 255.00 are the fee. Deferred 0.00.

Total revenue 400.00, fees 255.00, refund 255.00.

Example 3. Contract for the year 2026, price 3,650.00. A change on 2026-12-01 takes away 400.00, but only 310.00 are not yet earned. The request is refused.
