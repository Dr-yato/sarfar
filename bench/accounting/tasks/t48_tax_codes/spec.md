# Ticket AP-52: Tax of supplier invoices by tax code

**From:** Accounts Payable

When we key in a supplier invoice, every line gets a tax code. The invoice brings the extract of the tax code table that it needs, and the table says what each code stands for: its kind and its rate in percent. Please have the system work out the tax of the invoice and the tax summary we post, in the way the tax office expects.

The kinds of code:

- `standard` and `reduced`: the supplier charges us tax at the code's rate.
- `exempt`: there is no tax.
- `reverse_charge`: the supplier is in another EU country and charges no tax. We have to declare the tax ourselves, at the code's rate on the net amount, and we pay the supplier only the net amount.

Rates change now and then (think of the temporary cut in the second half of 2020), so the table can hold several versions of one code. Each version is valid from its `valid_from` date up to and including its `valid_to` date; the current version has no `valid_to`. What decides is the rate in force on the delivery date, not the invoice date. If a line has a tax code that the table does not know, or one with no version in force on the delivery date, reject the invoice; we would rather fix the table than guess.

A line's amount is its quantity times its unit price. Returned goods come as lines with a negative quantity. Most suppliers print net prices, but petrol stations and other small receipts print only prices that include the tax, and the clerk keys those lines with the gross price (`price_includes_tax`). Exempt and reverse-charge lines carry no tax, so for them a gross price is simply the net price.

The tax office wants the tax per tax code, not per line. For each code, work it out once on the total of its net-priced lines (that total × rate / 100) and once on the total of its gross-priced lines (the tax contained in that total: total × rate / (100 + rate)). Round each figure commercially to the cent. The code's base is its net-priced total plus its gross-priced total less the tax contained in it, so the gross prices we were charged stay exactly as printed.

Return the invoice number and one tax line for each tax code used on the invoice, in the order in which the codes first appear on the invoice lines: the code, its kind, the rate that applied, the base and the tax (for a reverse-charge code, the tax we declare ourselves; for an exempt code, zero). Then the net total (all bases), the tax the supplier charges us, the reverse-charge tax we declare ourselves, and the amount we pay the supplier: the net total plus the tax charged. All amounts are in EUR.

## Examples
Example 1. Invoice ER-2026-0311 from Bürobedarf Klein, invoice date 2026-03-12, delivered 2026-03-10. Tax codes: V19 standard 19% from 2007-01-01 to 2020-06-30, V19 standard 16% from 2020-07-01 to 2020-12-31, V19 standard 19% from 2021-01-01; V7 reduced 7% from 2007-01-01 to 2020-06-30, V7 reduced 5% from 2020-07-01 to 2020-12-31, V7 reduced 7% from 2021-01-01. Lines: 10 × 4.20 copy paper on V19, net; 2 × 12.50 reference books on V7, net; 1 × 11.90 desk lamp on V19, gross.

The rates in force on 10 March 2026 are 19% and 7%. V19: tax on the net-priced lines 42.00 × 19% = 7.98; tax contained in the gross-priced 11.90: 11.90 × 19 / 119 = 1.90, so base 42.00 + 11.90 − 1.90 = 52.00 and tax 7.98 + 1.90 = 9.88. V7: base 25.00, tax 1.75. Net total 77.00, tax charged 11.63, reverse-charge tax 0.00, amount payable 88.63.

Example 2. Invoice AT-5521 from Maschinenbau Huber GmbH (Austria), invoice date 2026-05-04, delivered 2026-04-30. Tax codes: RC19 reverse charge 19% from 2021-01-01; EX0 exempt 0% from 2007-01-01. Lines: 3 × 150.00 spare parts on RC19, net; 1 × 25.00 transport insurance on EX0, net.

RC19: base 450.00, tax 450.00 × 19% = 85.50, which we declare ourselves. EX0: base 25.00, tax 0.00. Net total 475.00, tax charged 0.00, reverse-charge tax 85.50, amount payable 475.00.
