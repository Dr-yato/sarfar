# Ticket AR-318: Credit notes for partial returns must credit what we charged

**From:** Accounts Receivable

When a customer sends back part of a delivery, we issue a credit note against the original invoice. Today the credit note is priced from the price list, so it does not match what the customer actually paid when the invoice had a discount, and after a few returns the credit notes for a line no longer add up to the invoice. Customers notice. Please change it so that a credit note credits exactly what we charged.

How our invoices are worked out: each line is quantity × unit price (net). If the invoice had a discount, that percentage was taken off every line, and each line was then rounded commercially to the cent. That rounded figure is what we charged for the line.

For the credit note:

- When only some of a line's units come back, credit the same share of what we charged for the line as the share of its units that come back, rounded commercially to the cent.
- Customers often return a line in several goes. When a return brings back the last units of a line, credit whatever is still left of that line after the earlier credit notes, so that all credit notes for a line add up to exactly what we charged for it. The earlier credit notes for the invoice were made the same way.
- A customer cannot return more units of a line than are still out with them. If that happens, reject the whole credit note so that someone looks at it.
- VAT on the credit note is worked out per rate (19% and 7%) on the credit note's net totals, and rounded commercially to the cent.

Return the net credited for each invoice line (in invoice order, 0.00 where nothing comes back), the net and VAT at 19%, the net and VAT at 7%, and the gross total of the credit note. All amounts are in EUR and given as positive numbers.

## Examples
Example 1. Invoice with a 5% discount: line 1, 6 × 12.99 at 19%; line 2, 4 × 7.50 at 7%. No earlier credit notes. Now returned: 2 units of line 1.

Result: line credits 24.68 and 0.00. Net 24.68 and VAT 4.69 at 19%; net 0.00 and VAT 0.00 at 7%; gross 29.37. (Line 1 was charged 74.04.)

Example 2. Invoice without a discount: line 1, 4 × 24.90 at 19%; line 2, 10 × 3.20 at 7%. One earlier credit note returned 1 unit of line 1. Now returned: 3 units of line 1 and 2 units of line 2.

Result: line credits 74.70 and 6.40. Net 74.70 and VAT 14.19 at 19%; net 6.40 and VAT 0.45 at 7%; gross 95.74.
