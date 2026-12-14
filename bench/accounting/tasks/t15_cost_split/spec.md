# Ticket CO-17: Split shared supplier invoices across cost centres

**From:** Controlling

Shared costs such as cleaning, IT support or the canteen arrive on one supplier invoice, and we split each invoice across our cost centres with a fixed key in percentages. At the moment someone does this by hand in a spreadsheet. Please let the system do it:

- The percentages of a key must add up to exactly 100. If they don't, reject the invoice so the key gets fixed. Don't scale the key.
- Split the net amount by the percentages and round each part commercially to the cent. If the parts then don't add up to the net amount, put the difference on the cost centre with the largest percentage (the first one in the key, if several share the largest).
- Split the VAT shown on the invoice separately, in the same way.
- Some cost centres belong to our training academy, whose courses are VAT-exempt. They cannot deduct input VAT, so their share of the VAT is part of their cost. For all other cost centres the VAT is recoverable and is not a cost.

Supplier credit notes come through the same way, with negative amounts, and are split by the same rules.

Return, for each cost centre in the order of the key: its code, its share of the net, its share of the VAT, and the cost booked on it. Then the total recoverable VAT. The costs plus the recoverable VAT always add up to the invoice gross.

All amounts are in EUR.

## Examples
Example 1. Net 1,000.00, VAT 190.00. Key: ADMIN 50%, SALES 30%, ACADEMY 20% (VAT-exempt).

Result:
- ADMIN: net 500.00, VAT 95.00, cost 500.00;
- SALES: net 300.00, VAT 57.00, cost 300.00;
- ACADEMY: net 200.00, VAT 38.00, cost 238.00.

Recoverable VAT 152.00.

Example 2. Net 500.00, VAT 95.00. Key: ADMIN 60%, SALES 30%.

Result: an error, because the key adds up to 90%.
