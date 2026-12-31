# Ticket TX-155: Figures for the VAT return

**From:** Tax

We want the figures of each VAT return worked out the same way every time, and to see what was left out.

You get the first and last day of the period, the VAT rates in force in percent, our and our suppliers' invoices and credit notes, the bad debts not yet relieved, the corrections of earlier periods, and the limit for corrections.

- A document belongs to the period in which its deciding day falls, the first and last day included. For our invoices that is the day of the supply, whatever the invoice says; for our credit notes, the day we issued them, whenever the supply was. We may deduct a supplier's invoice once the supply has taken place and we have the invoice: the later of the two days decides. For a supplier's credit note it is the day we received it.
- Documents of earlier or later periods are listed as left out and count nowhere.
- The tax on sales is worked out per rate and not taken from the invoices. The base of a rate is the net of our invoices, less our credit notes, less the relief for bad debts. Only this total is cut to whole euros: the cents are dropped, also when it is negative (-120.70 becomes -120). The tax is the base times the rate, rounded commercially to the cent.
- The input tax is the VAT exactly as printed on the suppliers' invoices, less that on their credit notes.
- A bad debt is relieved in this return if it was written off by the last day of the period, and the last day of the period is at least six months after the due date (six months after 31 December is 30 June). Otherwise it waits for a later return. The unpaid amount includes VAT; the relief is the net amount in it, at the rate of the invoice, rounded commercially to the cent for each debt.
- Corrections of earlier periods are added to this return. An amount above zero is VAT we still owe, one below zero VAT we paid too much. For the limit all corrections are taken together, owed against overpaid.

Payable is the output tax, less the input tax, plus the corrections. Below zero it is a refund. There is a line for every rate in force, in the order given, also when nothing was sold at it. Document and invoice numbers keep the order of the lists.

## What must be refused

The whole request is refused, without figures, when

- the corrections taken together come to more than the limit, owed or overpaid (exactly the limit is in order);
- a correction is not of a period that ended before this one starts;
- the period ends before it starts, or the limit is negative;
- no rate is given, one is given twice or is not from 0 to 100, or a document or bad debt has another rate;
- a document number or a bad debt occurs twice;
- a document has a negative amount, an unpaid amount is not above zero, or an invoice was written off before it was due;
- the data is bad: an amount or a decimal number that is not written as a string (a plain JSON number is refused), an amount finer than a cent, a currency other than EUR, an unknown field, a key written twice, a missing field, or a value of the wrong kind, such as an unknown kind of document or a day that does not exist.

## Examples
Example 1. First quarter of 2026, rates 19 and 7. Our invoices S-1 over 1,000.50 at 19% and S-2 over 200.00 at 7%, a supplier's invoice P-1 with 57.00 VAT, all supplied and dated in February.

Base 1,000.00 and tax 190.00 at 19%, base 200.00 and tax 14.00 at 7%. Output tax 204.00, input tax 57.00, payable 147.00. All three documents are reported.

Example 2. The same quarter and rates. Our invoice S-7 over 500.80 and our credit note S-8 over 120.30, both at 19%; a supplier's invoice with 95.10 VAT and a supplier's credit note with 9.50; a correction of 30.00 for the quarter before, limit 5,000.00.

Base 380.00, tax 72.20 at 19%; 0.00 at 7%. Input tax 85.60. Payable 72.20 - 85.60 + 30.00 = 16.60.

Example 3. A correction of 5,200.00 with a limit of 5,000.00: the request is refused.
