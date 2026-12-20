# Approval routing for an expense

Decide who must approve an expense. The thresholds are in EUR.

Rules:
1. Convert the amount to EUR: EUR amount = amount × rate, where `rates` maps a currency code to the number of EUR one unit of that currency is worth. Round the EUR amount to cents (2 places), with halves rounded away from zero, **before** comparing it with any threshold.
2. An amount already in EUR needs no rate: use 1, and ignore any "EUR" entry in `rates`.
3. Approvers, always in this order:
   - EUR amount below 500.00: ["manager"]
   - from 500.00 up to and including 5000.00: ["manager", "finance"]
   - above 5000.00: ["manager", "finance", "cfo"]
4. It is an error if the amount is zero or negative, if the currency is not EUR and has no entry in `rates`, or if the rate to be used is zero or negative. Never guess a rate.

Currencies have these minor units: EUR, USD and GBP have 2 decimal places, JPY has 0, KWD has 3. Every input amount is already a valid amount in its currency.

## Examples
Example 1: 120.00 EUR, rates {} gives ["manager"].
Example 2: 1000.00 USD, rates {"USD": 0.92} gives ["manager", "finance"] (920.00 EUR).
