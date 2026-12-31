# Ticket SD-140: Yearly customer rebates

**From:** Sales Accounting

Customers get a rebate on their turnover of a calendar year. You get the year, the rebate tiers, the customers (day of joining, guaranteed minimum, rebate already paid on account), and the documents: invoices and returns, all with positive amounts. Return one row for each customer, in the order of the request, and the two totals.

- **Turnover** is the customer's invoices dated in the year and not before the day of joining, less the returns for these invoices. A return belongs to the invoice it names and counts with it, whatever its own date: goods returned next January reduce the turnover of this year if the invoice is from this year, and goods returned this year for an older invoice change nothing.
- **Tiers.** Each tier has a starting turnover and a percentage. The percentage applies only to the part of the turnover above its start, up to the start of the next tier. Below the first start there is no rebate. Add up the parts exactly and round commercially to the cent once, at the end: this is the tier rebate.
- **Guaranteed minimum.** The rebate is the tier rebate or the guaranteed minimum, whichever is more. A customer whose turnover is zero gets no rebate, guarantee or not. For a customer who joined during the year, the minimum is reduced to one twelfth for each month from the month of joining to December, the month of joining counted in full, and rounded commercially to the cent.
- **On account.** What we have already paid is taken off the rebate, after the comparison with the minimum. If something is left, it is to pay. If we have paid too much, nothing is to pay and the excess is carried forward to next year.

The totals are those of the amounts to pay and of the amounts carried forward.

## What must be refused

The whole request is refused, without a result, for any of these, also when the document does not count for the year.

Business:
- returns that together are more than the invoice they name;
- a return that names no invoice, an invoice that is not in the request or is another customer's, or that is dated before its invoice;
- an invoice that names an invoice; a kind other than `invoice` and `return`;
- a document of a customer who is not in the request; a customer or document number that is there twice;
- a customer who joined after the year;
- no tiers, tiers not in rising order of their starts, a negative start, a percentage outside 0 to 100;
- a document amount of zero or less; a negative minimum or payment on account.

Bad data:
- an amount or a percentage written as a number: they are strings;
- an amount finer than a cent, or in a currency other than EUR;
- an unknown field, a field written twice, a missing field (the invoice number may be null or left out);
- a date that does not exist, or any other value of the wrong kind.

## Examples

All for 2025, tiers 1% from 10,000.00 and 3% from 50,000.00.

Example 1. K-10, no minimum, 300.00 on account: invoices 48,000.00 and 14,500.00, a return of 2,500.00 for the second. Turnover 60,000.00; 400.00 + 300.00 = 700.00; to pay 400.00.

Example 2. K-20, minimum 150.00, invoice 12,000.00: 20.00 from the tiers, so 150.00.

Example 3. An invoice of 900.00 and returns of 600.00 and 400.00 for it: refused.
