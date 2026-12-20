# Ticket FX-219: Price customer currency orders at our rates

**From:** Treasury, Retail FX desk

Customers can buy and sell foreign currency against their EUR account in online banking. The orders are priced in batches. Every morning Treasury sets a mid rate for each currency, quoted like the ECB reference rates: units of the foreign currency for 1 EUR (for example USD 1.0850). Please price the orders of a batch:

- **Customer rate.** A customer who buys foreign currency from us gets the mid rate less 1.50%. A customer who sells foreign currency to us gets the mid rate plus 1.00%. Round the customer rate commercially to four decimal places and use the rounded rate for the order.
- **Amounts.** The customer names either the foreign amount or the EUR amount, and we work out the other one at the customer rate. Round it commercially to the smallest unit of its currency: cents for EUR, USD, GBP and CHF, whole yen for JPY.
- **Minimum charge.** Our margin on an order is the difference between its EUR amount and the value of its foreign amount at the mid rate, rounded to the cent. We want to earn at least EUR 5.00 on every order: if the margin is less than that, the customer pays the rest as a fee.
- If there is no mid rate for the currency of an order, reject the whole batch. We never price an order at an old rate.

Return for each order, in the order given: the customer rate, the foreign amount, the EUR amount and the fee (0.00 when there is none). Then return the total of the fees in EUR.

## Examples
Example 1. Mid rates: USD 1.1000, GBP 0.8500.
- order 1: the customer buys USD 1,000.00
- order 2: the customer sells GBP to receive EUR 300.00

Result:
- order 1: rate 1.0835, USD 1,000.00, EUR 922.93, fee 0.00;
- order 2: rate 0.8585, GBP 257.55, EUR 300.00, fee 2.00 (GBP 257.55 is worth EUR 303.00 at the mid rate, so our margin is only 3.00);
- total fees 2.00.

Example 2. Mid rates: USD 1.1000.
- order 1: the customer buys CHF 500.00

Result: an error, because there is no CHF mid rate.
