# Ticket AR-340: Work out the final invoice of a project after deposit invoices

**From:** Accounts Receivable

For project work we bill deposits while the job runs and send a final invoice when it is done. The final invoices are still put together by hand, and the auditors found several projects where, over all invoices, we billed a cent too much or too little VAT. Please have the system work out the figures.

This is how a final invoice is built:

- At the top is the whole contract: the contract net, the VAT on it at the rate that applies to the final invoice, and the gross. VAT is rounded commercially to the cent.
- Then we take off every deposit invoice we issued for the project, paid or not, with the net and the VAT printed on it. Take these figures as they are and do not work the VAT out again. Some deposit invoices were made out for a round gross amount, and some were issued at the old rate before a VAT rate change.
- What is left is the remaining net and the remaining VAT. The deposit invoices and the final invoice together must show exactly the contract net and the VAT on it. After a rate cut the remaining VAT can even be negative; that is correct.
- Last comes the amount due. The final invoice replaces the deposit invoices, so the customer owes us the contract gross less the money we have actually received on the deposit invoices. A deposit invoice can still be unpaid or only part-paid. If the customer has already paid more than the contract gross, the amount due is negative and we refund it.

If the deposit invoices add up to more net than the contract net, do not produce a final invoice: reject it. This happens when the contract was reduced and nobody corrected the deposit invoices, and we have to sort that out first.

All amounts are in EUR.

Return the contract net, VAT and gross; the total net and the total VAT of the deposit invoices; the remaining net and the remaining VAT; the payments received; and the amount due.

## Examples
Example 1. Contract net 10,000.00 at 19%. Deposit invoices:
- net 3,000.00, VAT 570.00, paid 3,570.00;
- net 4,000.00, VAT 760.00, paid 4,760.00.

Result: contract 10,000.00 net, 1,900.00 VAT, 11,900.00 gross. Deposits 7,000.00 net and 1,330.00 VAT. Remaining 3,000.00 net and 570.00 VAT. Received 8,330.00. Amount due 3,570.00.

Example 2. Contract net 5,000.00 at 19%. Deposit invoices:
- net 2,000.00, VAT 380.00, paid 1,000.00.

Result: contract 5,000.00 net, 950.00 VAT, 5,950.00 gross. Deposits 2,000.00 net and 380.00 VAT. Remaining 3,000.00 net and 570.00 VAT. Received 1,000.00. Amount due 4,950.00.
