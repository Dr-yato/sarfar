# Ticket AR-204: Invoice the shipments of an order

**From:** Accounts Receivable

We deliver large orders in several shipments and invoice each shipment by itself. You get the order (lines, agreed freight, prepayment received), the customer's credit limit, their open balance (what they already owe us), and the shipments. Tell us which shipments to invoice, with which amounts, and which to hold.

Examine the shipments by date, those of the same day in the order of the request.

- **Goods.** A quantity of an order line is worth quantity times unit price less the discount, rounded commercially to the cent, once, at the end. For each of its lines, a shipment bills the worth of everything invoiced on that line so far, this shipment included, less what earlier invoices have billed on it. So a line that is invoiced completely has cost exactly its worth in the order.
- **Freight** is charged once, in full, on the first invoice.
- **Prepayment.** The customer paid it for goods, so it is never set against freight. Each invoice uses as much as is left, up to its goods.
- **To pay** is goods plus freight less the prepayment used.
- **Credit limit.** We issue the invoice when the open balance plus its amount to pay is within the limit; reaching the limit exactly is fine. An invoice with nothing to pay is always issued, even to a customer who is over the limit already. An issued invoice adds its amount to pay to the open balance.
- **Held.** Otherwise the shipment is held. It holds up nothing but itself: we go on with the next one. A held shipment gets no invoice, uses no prepayment, and its quantities do not count as invoiced; the freight goes on the first invoice we do issue.

Return the invoices and the numbers of the held shipments, both in the order examined, the prepayment left, and the open balance after all invoices.

## What must be refused

The whole request is refused, without a result, for any of these.

Business:
- shipments that together, held ones included, deliver more of a line than was ordered;
- an order line or a shipment number that is there twice;
- a shipment with no lines, with the same line twice, or with a line that is not on the order;
- a quantity of zero or less; a discount outside 0 to 100; a negative price, freight, prepayment, credit limit, or open balance.

Bad data:
- an amount or a percentage written as a number: they are strings;
- an amount finer than a cent, or in a currency other than EUR;
- an unknown field, a field written twice, a missing field;
- a date that does not exist, or any other value of the wrong kind.

## Examples

Example 1. 10 pumps at 120.00, freight 45.00, prepayment 500.00, limit 2,000.00, nothing owed. Shipment S-1 (4 pumps): goods 480.00, freight 45.00, prepayment 480.00, to pay 45.00. S-2 (6 pumps): goods 720.00, prepayment 20.00, to pay 700.00. Balance 745.00.

Example 2. 5 desks at 300.00 less 10%, no prepayment, limit 1,000.00, 400.00 owed. S-7 (2 desks): 540.00, balance 940.00. S-8 (3 desks): 810.00 would pass the limit, so it is held.

Example 3. 4 lamps ordered, 5 shipped: refused.
