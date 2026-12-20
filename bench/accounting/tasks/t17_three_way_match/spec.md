# Ticket AP-118: Three-way match before a supplier invoice is paid

**From:** Accounts Payable

Before we pay a supplier invoice we compare every invoice line with the purchase order (PO) and with what the warehouse has booked in. Today a clerk does this line by line. Please have the system do the check and tell us how much of the invoice can be paid.

**Price.** A supplier may charge a little more than the PO price, as long as it stays within our tolerance. The tolerance has two limits, and a line has to keep within both of them. The invoiced unit price may be at most a set percentage above the PO price. And the extra cost of the line, which is the price difference times the invoiced quantity, may be at most a set amount. A line that is exactly on a limit is still accepted. A price below the PO price is always fine. The two limits come with each request, because Purchasing changes them from time to time; at the moment they are 2% and €10.00.

**Quantity.** We only pay for goods that have arrived and have not been invoiced before. For each PO line we know the quantity received so far and the quantity already invoiced on earlier invoices; the difference is the open quantity. A line that bills more than the open quantity has a quantity problem. Suppliers sometimes bill the same PO line on more than one invoice line. The open quantity can only be used once, so go through the invoice from top to bottom: every line takes its quantity out of what is still open on its PO line, whether or not the line is held for its price.

**Result for each line:** `OK`, `PRICE`, `QUANTITY`, or `BOTH` when it has both problems, and the amount approved for payment:

- an OK line is approved as invoiced;
- a line with only a quantity problem is approved for the open quantity at the invoiced price, and the rest has to wait for the goods;
- a line with a price problem is not approved at all until Purchasing has cleared the price.

**Result for the invoice:** `PAY` if every line is OK, `HOLD` if nothing at all is approved, otherwise `PARTIAL`, together with the total amount approved.

All amounts are net amounts in EUR. VAT is added later in the payment run.

## Examples
Example 1. Tolerance 2% and 10.00.

PO: line 1, price 25.00, received 100, invoiced before 0; line 2, price 4.00, received 50, invoiced before 0.

Invoice:
- PO line 1, 100 pieces at 25.00;
- PO line 2, 50 pieces at 4.05.

Result: OK 2,500.00; OK 202.50 (the price is 1.25% above the PO price and the extra cost is 2.50); invoice PAY 2,702.50.

Example 2. Tolerance 2% and 10.00.

PO: line 1, price 12.00, received 40, invoiced before 30; line 2, price 80.00, received 5, invoiced before 0.

Invoice:
- PO line 1, 20 pieces at 12.00;
- PO line 2, 5 pieces at 84.00.

Result: QUANTITY 120.00 (only 10 pieces are open); PRICE 0.00 (5% above the PO price); invoice PARTIAL 120.00.
