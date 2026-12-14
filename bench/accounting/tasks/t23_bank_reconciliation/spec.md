# Ticket AR-377: Match incoming bank payments to open invoices

**From:** Accounts Receivable

Every morning we import the bank statement and match the customers' payments to their open invoices by hand. Please have the system do the first pass for one customer: their incoming payments from the statement, and their open-items list. Whatever the system cannot match with confidence it should leave for us.

Our invoice numbers look like `INV-1043`. Customers type them into the payment reference, in upper or lower case, sometimes with other words around them, and sometimes several numbers when they pay several invoices at once. The number has to be there in full: a reference to INV-1043 is not a payment of INV-104.

Work it like this:

1. **By reference.** First go through all the payments whose reference contains one or more of our invoice numbers. The payment settles those invoices if they are all still open and the amount received is their total, or less than their total by at most 15.00. A difference of up to 15.00 is the charge the customer's bank took off on the way, and we book it as bank charges. In every other case, such as an invoice that is not open (any more), a partial payment, or an overpayment, leave the payment for us. Do not try to match it by amount: the customer told us what it is for.
2. **By amount.** Then go through the payments with no invoice number in the reference. Such a payment settles an invoice only if exactly one invoice that is still open has exactly that amount. If no invoice or more than one has it, leave the payment for us.

Go through the payments in statement order in each step. An invoice can only be settled once.

For each payment, return the invoices it settles, in the order of the open-items list, and the bank charges booked on it. Then return the invoices that are still open, in the order of the list, and the total bank charges. All amounts are in EUR.

## Examples
Example 1. Payments: line 1, 1,190.00, reference "Invoice INV-2001"; line 2, 250.00, no reference. Open items: INV-2001 1,190.00; INV-2002 250.00; INV-2003 99.00.

Result: line 1 settles INV-2001, charges 0.00; line 2 settles INV-2002, charges 0.00. Still open: INV-2003. Total charges 0.00.

Example 2. Payments: line 1, 488.50, reference "INV-3005 INV-3007". Open items: INV-3005 300.00; INV-3006 75.00; INV-3007 200.00.

Result: line 1 settles INV-3005 and INV-3007, charges 11.50. Still open: INV-3006. Total charges 11.50.
