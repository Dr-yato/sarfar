# Ticket DEP-204: Payout statement for term deposits

**From:** Deposits Operations

Customers place money with us for a fixed term at a fixed rate. At the end of the term we pay back the deposit with the interest, less the tax we have to withhold. The payout statement is still prepared in a spreadsheet, and we want the core system to do it.

**Interest.** Interest is simple and paid in one amount at the end. It runs from the start date up to the maturity date. Each deposit carries the day-count convention it was sold with: `ACT/360`, `ACT/365F` or `30E/360`. We do not support any other convention yet, so reject a deposit with any other one. Round the interest commercially to the cent.

**Breaking a deposit.** A customer may ask for the money back before maturity. The deposit then earns only our break rate instead of the agreed rate, from the start date up to the day it is paid back, under the same convention. A deposit paid back less than 30 calendar days after it was placed earns no interest at all.

**Tax.** We withhold capital gains tax of 25% on the interest, plus solidarity surcharge of 5.5% of that tax. Many customers have given us an exemption order, and the part of this year's exemption that is not used up yet is passed in: interest up to that amount is tax free, and only the rest is taxed. The tax and the surcharge are each rounded down to the cent, in the customer's favour.

All amounts are in EUR.

Return the interest, the part of the exemption used, the capital gains tax, the solidarity surcharge, and the amount we pay out: the deposit plus interest, less tax and surcharge.

## Examples
Example 1. 10,000.00 at 3.0% a year, ACT/360, from 2025-01-15 to 2025-07-15, held to maturity; no exemption left.

Result: interest 150.83 (181 days); exemption used 0.00; tax 37.70; surcharge 2.07; payout 10,111.06.

Example 2. 50,000.00 at 2.5% a year, 30E/360, from 2025-03-01 to 2026-03-01, paid back on 2025-09-01 at the break rate of 0.5%; exemption left 100.00.

Result: interest 125.00 (180 days at 0.5%); exemption used 100.00; tax 6.25; surcharge 0.34; payout 50,118.41.
