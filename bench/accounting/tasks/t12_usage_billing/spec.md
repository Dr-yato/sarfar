# Ticket BILL-73: Monthly usage invoices for the metered plans

**From:** Billing

From next month we sell metered plans, and the invoice run has to price the usage. This is how a month is invoiced:

- Every plan includes a number of units per month free of charge. Only the units used above that are billable.
- The billable units are priced with the plan's price table. The tiers of the table count billable units, so the first billable unit is unit 1 of the first tier. A tier "up to 10,000" includes unit 10,000.
- We sell two kinds of plan:
  - **graduated:** each tier's units are charged at that tier's price (the first 10,000 at the first price, the next ones at the second price, and so on);
  - **volume:** all billable units are charged at one price, the price of the tier that the month's billable quantity falls into.
- Unit prices have up to four decimal places. The usage charge is one line on the invoice: work it out exactly and round it once, commercially, to the cent. Do not round tier by tier.
- Every plan has a minimum monthly charge. If the usage charge is below it, the invoice gets a second line, "minimum charge top-up", for the difference.
- Then comes 19% VAT on the net total, rounded commercially to the cent.

The invoice shows the billable units, the usage charge, the top-up (0.00 if there is none), the net total, the VAT, and the gross total. All amounts are in EUR.

## Examples
Both examples use this price table: up to 10,000 units at 0.0120; up to 50,000 units at 0.0095; above that 0.0070. The plan includes 1,000 units and has a minimum charge of 25.00.

Example 1. Graduated plan, 13,500 units used.

Result: 12,500 billable units; usage charge 143.75; top-up 0.00; net 143.75; VAT 27.31; gross 171.06.

Example 2. Volume plan, 13,500 units used.

Result: 12,500 billable units; usage charge 118.75; top-up 0.00; net 118.75; VAT 22.56; gross 141.31.
