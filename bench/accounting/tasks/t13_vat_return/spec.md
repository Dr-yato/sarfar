# Ticket TAX-41: Figures for the monthly VAT return

**From:** Tax

Each month we file the German VAT return. Today we build the figures in a spreadsheet from the documents of the period. Please have the system work them out from the period's documents instead.

What we have in a period:

- Our sales invoices at 19% or 7%. The VAT we charged is output VAT that we owe.
- Our sales at 0%: exports to customers outside the EU, and reverse-charge sales to business customers in other EU countries. There is no German VAT on them; we only report their net value as tax-free sales.
- Invoices from German suppliers. The VAT on them is input VAT that we can deduct.
- Invoices from suppliers in other EU countries. They charge no VAT (reverse charge). We declare the German VAT on these purchases ourselves as acquisition VAT, at the rate that applies to what we bought, and where we are entitled to deduct we claim the same amount back as input VAT.
- Credit notes, from us or from our suppliers. A credit note reverses part or all of an invoice of the same kind.

We also rent out residential flats, which is VAT-exempt, so we cannot deduct VAT on purchases for that part of the business. Those purchase documents are marked as not deductible.

Take the VAT exactly as printed on each document; do not recalculate it from the net, because the amounts on the document are what we charged or were charged. On invoices and credit notes from EU suppliers no VAT is printed, so work it out for each document: net times the German rate, rounded commercially to the cent.

All amounts on the documents are in EUR and printed as positive numbers, also on credit notes.

Return:
- the output VAT on our sales at 19%, and at 7%;
- our tax-free sales (net);
- the acquisition VAT on EU purchases (all rates together);
- the deductible input VAT (including the input VAT on EU purchases);
- the balance: output VAT plus acquisition VAT, less input VAT. Positive means we pay the tax office; negative means we get a refund.

## Examples
Example 1. Documents:
- sales invoice, 19%, net 1,000.00, VAT 190.00;
- sales invoice, 7%, net 200.00, VAT 14.00;
- invoice from a German supplier, 19%, net 500.00, VAT 95.00, deductible.

Result: output VAT 190.00 at 19% and 14.00 at 7%; tax-free sales 0.00; acquisition VAT 0.00; input VAT 95.00; balance 109.00.

Example 2. Documents:
- sales invoice, 0% (export), net 800.00;
- invoice from a supplier in France, 19%, net 300.00, deductible;
- invoice from a German supplier, 19%, net 100.00, VAT 19.00, deductible.

Result: output VAT 0.00 at 19% and 0.00 at 7%; tax-free sales 800.00; acquisition VAT 57.00; input VAT 76.00; balance -19.00 (a refund).
