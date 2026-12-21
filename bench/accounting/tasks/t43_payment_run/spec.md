# Ticket AP-118: Proposal for the supplier payment run

**From:** Accounts Payable

We pay our suppliers in payment runs, normally on Mondays and Thursdays. Before each run the system should propose what to pay, so that the clerk only checks and releases it. You get the date of this run, the date of the next run, our suppliers with their bank accounts, and the open items.

Our policy is to pay as late as we can without paying late and without losing a cash discount. An invoice waits for the next run when it can still be paid on time then: on or before its due date, and, as long as its discount is still open, on or before the last day of the discount. Otherwise it is paid in this run.

- When an invoice is paid while its discount is still open on the run date, we take the discount: the invoice amount times the discount percentage, rounded commercially to the cent, for each invoice on its own.
- A discount whose last day was before the run date is lost. The invoice is then paid in full, in the run before it falls due.
- All open credit notes of a supplier go into the run, whatever their dates, at their full amount, and are set against the invoices we pay that supplier.
- Items with a payment block are disputed: they are neither paid nor netted.
- We make one payment per supplier. If what we would pay a supplier comes to zero or less, we make no payment to them this time, and all their items stay open for a later run.

The proposal lists the payments in order of supplier number. Each payment shows the supplier number and name, the bank account, the items in it in the order of the open-item list (credit notes included), each with its open amount, the discount taken and the amount paid, and then the payment's total discount and amount. The bank account never appears in full on a proposal: show four stars and the last four characters of the IBAN. Last come the total of all payments and the total discount taken. All amounts are in EUR.

## Examples
Example 1. Run 2026-05-04, next run 2026-05-07. Supplier 70010 Nordwerk GmbH, IBAN DE89370400440532013000.
- 5100231: 1,200.00, due 2026-05-06, no discount.
- 5100240: 800.00, due 2026-05-29, 2% until 2026-05-05.
- 5100244: 450.00, due 2026-05-20, no discount.

Result: one payment to 70010, account ****3000: 5100231 1,200.00, no discount, paid 1,200.00 (it would be late on 7 May); 5100240 800.00, discount 16.00, paid 784.00 (the discount ends before 7 May). Payment 1,984.00 with discount 16.00. 5100244 waits. Total 1,984.00, discount taken 16.00.

Example 2. Run 2026-05-07, next run 2026-05-11. Suppliers 70020 Carta Uffici SRL, IBAN IT60X0542811101000000123456, and 70030 Bureau Lefevre SARL, IBAN FR1420041010050500013M02606.
- 70020, 9100: 300.00, due 2026-05-08, no discount.
- 70020, 9105: credit note -50.00, due 2026-05-02.
- 70030, 6620: 500.00, due 2026-06-06, 3% until 2026-05-17.

Result: one payment to 70020, account ****3456: 9100 300.00, paid 300.00; 9105 -50.00, paid -50.00; payment 250.00, no discount. Invoice 6620 waits: its discount is still open on 11 May. Total 250.00, discount taken 0.00.
