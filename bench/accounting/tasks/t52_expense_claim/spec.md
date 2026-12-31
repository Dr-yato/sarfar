# Ticket TE-091: Settle a travel expense claim

**From:** Travel and Expenses

After a trip an employee sends one claim: first and last day, the day it was submitted, our rates and limits, the advance already paid, the meals provided free of charge, and the receipts. Work out the daily allowances, what we pay on each receipt, the settlement, and who must approve.

- **Allowance.** Each day gets the full rate, but the first and the last day the partial rate. A one-day trip is one partial day.
- **Provided meals** reduce the allowance of their day: breakfast by 20%, lunch and dinner by 40% each. The percentages are of the full rate, on a partial day too; round each reduction commercially to the cent. An allowance never goes below zero.
- **Receipts:**
  - `ticket` (train, flight): paid in full.
  - `hotel`: paid up to the hotel cap times the nights on that receipt. A cheap hotel does not make room for an expensive one.
  - `local` (taxi, bus): the local cap is for all local receipts of one day together, used up in the order of the claim.
  - `meal`: never paid, because the allowance covers meals.
- **Late receipts.** A receipt dated more than 90 days before the day of submission is not paid, whatever its kind.
- **Settlement.** The total is all allowances plus all we pay on receipts. The employee gets what it exceeds the advance by, or owes the company what it falls short.
- **Approval** looks at what was claimed, not at what we pay: all receipts at their full amounts, without the allowances. Up to the manager limit, nobody (`none`); above it, up to the director limit, `manager`; above that, `director`. A hotel receipt above its cap, late or not, needs at least `manager`.

Return one entry for each day, in order; one for each receipt, in the order of the claim; then total, settlement, and approval.

## What must be refused

The whole claim is refused, without a result, for any of these.

Business:
- a trip that ends before it starts, or a claim submitted before the trip ended;
- a receipt dated outside the trip; only a `ticket` may be dated before the first day;
- a receipt number that is there twice; a kind we do not know; an amount of zero or less;
- a hotel receipt without nights, or nights on another kind;
- provided meals for a day outside the trip, or twice for one day;
- a negative rate, cap, limit, or advance; a partial rate above the full rate; a manager limit above the director limit.

Bad data:
- an amount written as a number: they are strings;
- an amount finer than a cent, or in a currency other than EUR;
- an unknown field, a field written twice, a missing field;
- a date that does not exist, or any other value of the wrong kind.

## Examples

All with rates 28.00 and 14.00, hotel cap 110.00, local cap 40.00, limits 500.00 and 2,000.00.

Example 1. 9 to 11 March, advance 200.00, breakfast provided on the 10th. Allowances 14.00, 22.40, 14.00. Train 89.90 and hotel 210.00 (2 nights) are paid in full. Total 350.30, the employee gets 150.30, no approval.

Example 2. 14 April only, advance 100.00. Allowance 14.00, taxi 31.50, a restaurant bill of 46.00 is not paid. Total 45.50, 54.50 goes back to the company.

Example 3. A taxi dated the day after the trip: refused.
