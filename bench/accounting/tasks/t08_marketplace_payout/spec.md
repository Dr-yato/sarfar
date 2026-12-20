# Ticket PAY-57: Seller payouts for marketplace orders with several sellers

**From:** Marketplace Finance

A customer order on our marketplace can contain items from several sellers. The customer pays us once, and after delivery we pay each seller out. Payouts are done by hand at the moment and they don't always add up. Please work out the payout statement for one order:

- **Item value.** A seller's item value is quantity × unit price for all of its items in the order.
- **Commission.** We charge each seller 15% of its item value, rounded commercially to the cent, but at least 2.00 per seller per order.
- **Vouchers.** An order may have a voucher, which the customer deducts from the price. Vouchers are our marketing: we pay for them, and sellers are paid on their full item value. Each seller's statement still shows its share of the voucher, split in proportion to item value.
- **Payment fee.** The payment provider charges 1.2% of what the customer paid, rounded commercially to the cent, plus 0.25. The sellers carry this fee: split it between them in proportion to what the customer paid for each seller's items, that is item value less the seller's voucher share.

Both splits must add up exactly. Work each share out to the cent, rounding down, then hand out the cents still missing one at a time, first to the share that lost the most in the rounding. Between two shares that lost the same, the lower seller number goes first.

A seller's payout is its item value less its commission and its share of the payment fee. Our net from the order is the commission we earn less the voucher. The payouts, our net and the payment fee together are exactly what the customer paid.

Return one line per seller, by seller number: voucher share, commission, fee share and payout. Then the payment fee and our net. All amounts are in EUR. The voucher is never more than the order.

## Examples
Example 1. Seller 1: 2 × 20.00. Seller 2: 1 × 60.00. No voucher.

Result:
- seller 1: voucher 0.00, commission 6.00, fee 0.58, payout 33.42;
- seller 2: voucher 0.00, commission 9.00, fee 0.87, payout 50.13;
- payment fee 1.45, our net 15.00.

Example 2. Seller 4: 3 × 10.00. Seller 2: 1 × 50.00. Voucher 8.00.

Result:
- seller 2: voucher 5.00, commission 7.50, fee 0.69, payout 41.81;
- seller 4: voucher 3.00, commission 4.50, fee 0.42, payout 25.08;
- payment fee 1.11, our net 4.00.
