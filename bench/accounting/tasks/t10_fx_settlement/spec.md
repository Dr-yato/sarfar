# Ticket TR-57: Exchange gains and losses when foreign-currency invoices are paid

**From:** Treasury

We invoice some customers in their own currency (USD, GBP, JPY and others). When such an invoice goes out, Accounting books the receivable in EUR at that day's rate. When the customer pays, the bank converts the money at the rate of the payment day, so we receive more or fewer EUR than we booked. Today we work out these differences in a spreadsheet at month end. Please calculate them for every incoming payment instead.

For each payment on an invoice we need three figures:

- **EUR received:** the payment converted at its own rate. Our rates are quoted the way the ECB publishes them: units of the foreign currency for 1 EUR (for example 1.0850 USD).
- **Booked EUR cleared:** the part of the booked EUR receivable that this payment settles. A part payment clears the same share of the booked EUR amount as it pays of the full invoice amount, so a payment of a quarter of the invoice clears a quarter of what was booked. The payment that brings the invoice to zero clears whatever booked EUR is still open at that point, so that nothing is left on the receivable.
- **Exchange difference:** EUR received minus booked EUR cleared. A gain is positive, a loss is negative.

Round EUR amounts commercially to the cent.

After the payments, we also need what is still open on the invoice: the amount in the invoice currency and the booked EUR.

Payments are given in the order they arrived. A customer cannot pay more than is open. If a payment is larger than what is still open on the invoice when it arrives, reject the whole request and post nothing; we look at those by hand.

## Examples
Example 1. Invoice USD 10,000.00, booked at EUR 9,199.63.
- payment USD 4,000.00 at 1.0500
- payment USD 6,000.00 at 1.1000

Result: first payment EUR 3,809.52 received, 3,679.85 cleared, difference 129.67; second payment EUR 5,454.55 received, 5,519.78 cleared, difference -65.23. Still open: USD 0.00 and EUR 0.00.

Example 2. Invoice JPY 1,500,000, booked at EUR 9,202.45.
- payment JPY 600,000 at 165.20

Result: EUR 3,631.96 received, 3,680.98 cleared, difference -49.02. Still open: JPY 900,000 and EUR 5,521.47.
