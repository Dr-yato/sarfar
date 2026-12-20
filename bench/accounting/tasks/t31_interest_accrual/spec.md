# Ticket SV-118: Interest on savings accounts at the end of the interest period

**From:** Savings Operations

Our savings accounts earn interest, and we credit it at the end of each interest period: a quarter for most products, a year for some. The old batch program is being retired. Please write the calculation for one account and one period.

- You get the balance at the start of the period, the movements of the period and the rate table of the product.
- Interest follows the value date. A deposit earns interest from its value date on, and money that is withdrawn stops earning from its value date on. The movements come in the order they were booked, so the value dates can be out of order, and there can be several movements with the same value date.
- The rate table gives each rate with the first day it applies. From that day on the new rate applies to the whole balance. The table goes back several years, and it may already hold a rate for a later period.
- The first day and the last day of the period both earn interest.
- The days are counted with the day-count convention of the product. We use `ACT/365` (actual days over a year of 365 days, in leap years too), `ACT/360` (actual days over a year of 360 days) and `30E/360` (every month counts as 30 days and the year as 360; the 31st of a month counts as the 30th). With `30E/360`, count from one value date or rate date to the next, and for the last stretch to the first day after the period. We use no other convention: reject anything else, do not guess.
- The interest of the period is added up without rounding and is rounded once, commercially to the cent, when it is credited. It is credited on top of the balance at the end of the period.

All amounts are in EUR, and the rates are in percent per year.

Return the number of interest days in the period (counted by the convention), the interest, and the balance after the interest is credited.

## Examples
Example 1. Convention ACT/365, period 2025-01-01 to 2025-03-31, opening balance 10,000.00. Rate table: 2.00% from 2024-07-01.
- deposit of 2,000.00, value date 2025-02-15.

Result: 90 interest days, interest 54.25, balance 12,054.25. (45 days on 10,000.00 and 45 days on 12,000.00.)

Example 2. Convention 30E/360, period 2025-04-01 to 2025-06-30, opening balance 8,000.00. Rate table: 1.50% from 2024-01-01, 1.75% from 2025-06-01.
- withdrawal of 3,000.00, value date 2025-05-10.

Result: 90 interest days, interest 24.67, balance 5,024.67. (39 days on 8,000.00 at 1.50%, 21 days on 5,000.00 at 1.50% and 30 days on 5,000.00 at 1.75%.)
