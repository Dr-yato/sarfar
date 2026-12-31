# Ticket FA-063: Fixed-asset schedule for a year

**From:** Fixed Assets

We need a movement schedule for one calendar year. You get the year and the assets, each with cost, residual value, purchase date, useful life in months, and, for some, a change of useful life or a sale.

- **Straight line.** Cost less residual value is spread evenly over the months of the useful life. The first of these is the month of purchase if we bought on or before the 15th, otherwise the month after.
- **Rounding.** Round the depreciation accumulated from the start commercially to the cent; a year's depreciation is the accumulated amount at its end less that at its start.
- **Change of useful life.** The new life is the whole life, counted from the same first month, not the months that remain. It takes effect on 1 January of the year in which it was decided, whatever the day. Earlier years stay as they were: the book value on 31 December before, less the residual value, is spread evenly over the months of the new life left then, and accumulating and rounding start afresh. Decided in the year of purchase, it simply replaces the old life. A change decided after the year of the schedule does not affect it yet.
- **Sale.** The month of the sale gets no depreciation. The book value then left is the disposal; the gain or loss is the proceeds less this book value (a loss is negative).

The schedule has one row for each asset we owned on at least one day of the year, in the order of the request; fully depreciated assets we still own stay on it. The opening value is the book value on 1 January, zero for an asset bought during the year; the addition is the cost of an asset bought during the year; then depreciation, disposal, and closing value on 31 December, zero after a sale. The gain or loss is null for an asset not sold in the year. Below, the totals of the five columns.

## What must be refused

The whole request is refused, without a result, for any of these, also when the asset would not be on the schedule.

Business:
- a new useful life that has already run out on 31 December before the change takes effect, whatever the year of the schedule;
- a change decided before the purchase or after the sale, or a sale before the purchase;
- a cost of zero or less, a residual value below zero or above the cost, negative proceeds;
- a useful life, old or new, of less than one month;
- an asset number that is there twice, or a year of the schedule before 1900 or after 2200.

Bad data:
- an amount written as a number: they are strings;
- an amount finer than a cent, or in a currency other than EUR;
- an unknown field, a field written twice, a missing field (the change and the sale may be null or left out);
- a date that does not exist, or any other value of the wrong kind.

## Examples

Example 1. Schedule for 2025. A van: 24,000.00, residual 6,000.00, bought 10 March 2025, 60 months. 10 months of 300.00: addition 24,000.00, depreciation 3,000.00, closing 21,000.00.

Example 2. Schedule for 2026. A press: 12,000.00, no residual, bought 20 June 2024, 48 months, sold 5 May 2026 for 6,000.00. 6 months by the end of 2024, 18 by the end of 2025: opening 7,500.00. Four months: 1,000.00. Disposal 6,500.00, loss 500.00.

Example 3. As 2, but sold in 2023: refused.
