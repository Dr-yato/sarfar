# Ticket CS-466: Refunds for orders paid with more than one payment method

**From:** Accounting (web shop), with Customer Service

Customers can pay one order with several payment methods: a gift card, store credit from an earlier return, and a card for the rest. When they send back part of such an order, Customer Service decides by hand where the money goes, and the VAT team then corrects the VAT from a spreadsheet. Both go wrong too often. Please work out the refund for one return:

- We refund the price paid for each unit that comes back. Our prices include VAT. Shipping is refunded only when the whole order has come back, counting the earlier returns of the same order.
- A customer cannot send back more units of a line than they still have. If that happens, reject the return so that Customer Service looks at it.
- Money goes back to the card first, up to what was paid by card less what we have already refunded to the card for earlier returns. Whatever the card cannot take goes back to the gift card in the same way, and only then to store credit. (Card money is real money; refunding it last leads to chargebacks.)
- Gift cards and store credit are only means of payment, so how the order was paid does not change the VAT. We correct the VAT per rate on the total refunded at that rate: gross × rate / (100 + rate), rounded commercially to the cent. Our items are at 19% or 7%; shipping is at 19%.

Return the amount refunded to each payment of the order, in the order the payments are listed, then the gross refunded and the VAT correction at 19%, and the gross refunded and the VAT correction at 7%. All amounts are in EUR.

## Examples
Example 1. Order: 2 × 24.99 at 19%, 1 × 12.00 at 7%, shipping 4.95. Paid: gift card 25.00, card 41.93. Nothing returned before. Now coming back: 1 × 24.99.

Result: gift card 0.00, card 24.99. At 19%: gross 24.99, VAT 3.99. At 7%: gross 0.00, VAT 0.00.

Example 2. Order: 1 × 89.00 at 19%, 2 × 15.00 at 7%, free shipping (0.00). Paid: card 50.00, gift card 69.00. Nothing returned before. Now coming back: the item at 89.00.

Result: card 50.00, gift card 39.00. At 19%: gross 89.00, VAT 14.21. At 7%: gross 0.00, VAT 0.00.
