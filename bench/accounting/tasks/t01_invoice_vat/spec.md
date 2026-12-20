# Invoice totals with VAT by rate

Compute the net, VAT and gross totals of an invoice.

Each line has a quantity (a whole number; negative for a credit line), a unit price in the invoice's currency, a discount in percent (0 to 100, may have decimals such as 12.5), and a VAT rate in whole percent (such as 0, 7, 19).

Rules:
1. Line net = quantity × unit price × (100 − discount) / 100, rounded to the currency's minor unit.
2. Group the lines by VAT rate. For each rate, add up the line nets of that rate (already rounded), then compute that rate's VAT = rate total × rate / 100, rounded to the currency's minor unit. VAT is computed once per rate, never per line.
3. Invoice net = sum of all line nets. Invoice VAT = sum of the per-rate VAT amounts. Gross = net + VAT.
4. An invoice with no lines has net, VAT and gross all zero.

Rounding: always to the currency's minor unit, with halves rounded away from zero (2.345 → 2.35, −2.345 → −2.35, 0.5 JPY → 1 JPY).
Minor units: EUR and USD have 2 decimal places, JPY has 0. Every amount in the input is already a valid amount of the invoice's currency.

## Examples
Example 1, currency EUR:
- 2 × 10.00, discount 0, VAT 19
- 1 × 5.50, discount 10, VAT 7

Result: net 24.95, VAT 4.15, gross 29.10.
(Line nets are 20.00 and 4.95. VAT at 19% is 3.80, and VAT at 7% is 0.3465, which rounds to 0.35.)

Example 2, currency JPY, no lines: net 0, VAT 0, gross 0.
