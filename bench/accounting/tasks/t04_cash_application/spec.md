# Ticket AR-212: Auto-apply customer payments that come without a remittance advice

**From:** Accounts Receivable

Some customers pay without telling us which invoices the money is for. Today we apply these payments by hand. Please have the system do it the way we do it:

- Use up any credit notes the customer has open first, together with the payment.
- Then settle invoices oldest first, by invoice date. If two invoices have the same date, the one with the lower number goes first.
- Many of our invoices have early-payment terms such as "2% within 10 days" (`discount_pct` and `discount_days`; 0 means no discount). If the payment arrives in time, the customer may take the discount, so the invoice is settled by paying the rest.
- If there is not enough left to settle an invoice, put what is left on it as a part payment. A part payment does not earn the discount.
- Anything left over stays on the customer's account.

All amounts are in EUR. Round cents the usual commercial way.

For each invoice that money was applied to, return its number, the amount applied, and the discount granted, in the order they were applied. Then return the amount left on the account. Do not list invoices that received nothing.

## Examples
Example 1. Payment of 1,000.00 on 2025-03-15:
- invoice 101, 2025-03-01, 600.00, no discount;
- invoice 102, 2025-03-10, 400.00, 2% within 10 days.

Result: 101 applied 600.00, discount 0.00; 102 applied 392.00, discount 8.00; 8.00 left on account.

Example 2. Payment of 300.00 on 2025-03-15:
- invoice 101, 2025-03-01, 600.00, no discount.

Result: 101 applied 300.00, discount 0.00; 0.00 left on account.
