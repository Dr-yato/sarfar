# Ticket GL-118: Revaluation of open foreign-currency items at closing

**From:** General Ledger

At every closing we have to value our open receivables and payables in foreign currencies at the closing rate. We still do this in a spreadsheet, and the auditors want it out of there. Please calculate the revaluation run for us.

- Every open item comes with its open amount in the foreign currency and the EUR amount this is booked at, which is its value at the rate of the day it was posted. The postings of a revaluation are reversed before the next run, so every run starts from these original amounts.
- Each item is valued on its own: its open amount at the closing rate, rounded commercially to the cent. We use the ECB reference rates, which say how many units of the foreign currency 1 EUR buys (for example 1.0850 USD).
- The difference between this EUR value and the booked amount is an unrealised exchange gain or loss. A receivable that is worth more EUR than booked is a gain. A payable that is worth more EUR than booked is a loss.
- We report under German commercial law. For items that fall due no later than one year after the closing date we book gains and losses alike. For items that fall due later we book losses only: an unrealised gain on such an item must not be shown, so the item stays at its booked amount.
- Gains and losses are posted to different accounts and are not netted. For every currency we need the total of the gains booked and the total of the losses booked, and the same two totals for the whole run.
- If there is no closing rate for the currency of an item, stop the whole run. We do not want half a revaluation in the ledger.

Return for each item, in the order given: its number, the EUR amount it stands at after the run, and the difference booked (a gain as a positive figure, a loss as a negative one, 0.00 when nothing is booked). Then for each currency that has open items, in alphabetical order of the currency code: the gains and the losses (as a negative figure). Then the gains and the losses of the whole run.

## Examples
Example 1. Closing date 2025-12-31. Closing rate: USD 1.1000.
- item 1, receivable, USD 11,000.00, booked at EUR 10,476.19, due 2026-01-31
- item 2, receivable, USD 2,200.00, booked at EUR 1,913.04, due 2026-03-15

Result: item 1 stands at 10,000.00, difference -476.19; item 2 stands at 2,000.00, difference 86.96. USD: gains 86.96, losses -476.19. Whole run: gains 86.96, losses -476.19.

Example 2. Closing date 2025-12-31. Closing rates: USD 1.1000, GBP 0.8700.
- item 7, payable, USD 5,500.00, booked at EUR 4,782.61, due 2026-02-15
- item 8, receivable, GBP 8,700.00, booked at EUR 10,235.29, due 2027-06-30
- item 9, payable, GBP 4,350.00, booked at EUR 5,178.57, due 2026-01-20

Result: item 7 stands at 5,000.00, difference -217.39; item 8 stands at 10,000.00, difference -235.29; item 9 stands at 5,000.00, difference 178.57. GBP: gains 178.57, losses -235.29. USD: gains 0.00, losses -217.39. Whole run: gains 178.57, losses -452.68.
