# Ticket FIN-88: Correct VAT on invoices to customers outside Germany

**From:** Finance

We are a German company selling physical goods, which we ship from our warehouse in Germany. The invoicing tool currently charges German VAT on every invoice, and that is wrong for some customers. Please fix the VAT calculation:

- **Customers in Germany:** normal German VAT, of course.
- **Business customers in another EU country** who give us their VAT ID: reverse charge.
- **Private customers in other EU countries** (no VAT ID): we are below the OSS threshold, so normal German VAT.
- **Customers outside the EU:** export delivery.

Our goods are either standard-rated (19%) or reduced-rated (7%; books and food). Shipping is charged once per invoice and follows the goods it ships. On an invoice with both kinds of goods, split the shipping between the two rates in proportion to the net value of the goods. Work out each part to the cent, rounding down, and give any cent left over to the part with the larger goods value.

VAT is calculated per rate on the invoice totals, and rounded commercially to the cent.

Return:
- the treatment: `GERMAN_VAT` (German VAT charged), `REVERSE_CHARGE`, or `EXPORT`;
- the net amount at 19%, at 7%, and at 0% (no German VAT charged);
- the VAT at 19% and at 7%;
- the total net, the total VAT, and the gross.

All amounts are in EUR. Country codes are ISO 3166 alpha-2 (`DE`, `FR`, `CH`, …).

## Examples
Example 1. Country DE, no VAT ID; goods 100.00 standard and 50.00 reduced; no shipping.

Result: GERMAN_VAT. Net 100.00 at 19%, 50.00 at 7%, 0.00 at 0%. VAT 19.00 and 3.50. Totals: net 150.00, VAT 22.50, gross 172.50.

Example 2. Country AT, VAT ID ATU12345678; goods 200.00 standard; shipping 10.00.

Result: REVERSE_CHARGE. Net 0.00 at 19%, 0.00 at 7%, 210.00 at 0%. VAT 0.00 and 0.00. Totals: net 210.00, VAT 0.00, gross 210.00.
