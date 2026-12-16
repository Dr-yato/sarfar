# Ticket ACQ-142: Daily settlement for our card-acceptance merchants

**From:** Merchant Services Operations

Every night we settle the card payments each merchant took that day and pay the money out to the merchant's account. Today the settlement is put together by hand from three reports. Please build it for one merchant and one day:

- **Sales.** We charge a fee on every sale under the merchant's contract: a percentage of the sale plus a fixed amount per sale, for example 1.40% + 0.10. Each sale's fee is worked out on its own, with the percentage part rounded commercially to the cent. Most contracts also have a minimum fee per sale: if the fee comes to less than the minimum, we charge the minimum.
- **Refunds.** A refund goes back to the cardholder out of the settlement. We charge no fee on a refund, and the fee on the original sale is not given back.
- **Chargebacks.** When a cardholder's bank claws a payment back, the amount is taken out of the settlement, and we charge the merchant the chargeback fee from the contract on top.
- **Payout.** The merchant gets the sales less refunds, chargebacks and all fees. If an earlier settlement left the merchant owing us money, that is taken off as well. If the result is negative, we pay nothing out and carry the negative amount forward to the next settlement.

Return the fee for each transaction, in the order given (0.00 for a refund). Then return the totals of sales, refunds and chargebacks (each as a positive figure), the total fees, the payout, and the amount carried forward (0.00, or a negative figure). All amounts are in EUR.

## Examples
Example 1. Contract: 1.40% + 0.10, minimum 0.25, chargeback fee 15.00. Nothing carried from earlier.
- S1 sale 100.00
- S2 sale 10.00
- R1 refund 20.00

Result: fees 1.50, 0.25, 0.00. Sales 110.00, refunds 20.00, chargebacks 0.00, fees 1.75, payout 88.25, carried forward 0.00. (The fee on S2 would be 0.24, which is below the minimum.)

Example 2. Contract: 2.50%, no fixed part, no minimum, chargeback fee 20.00. Carried from earlier: -30.00.
- A sale 200.00
- B chargeback 50.00

Result: fees 5.00, 20.00. Sales 200.00, refunds 0.00, chargebacks 50.00, fees 25.00, payout 95.00, carried forward 0.00.
