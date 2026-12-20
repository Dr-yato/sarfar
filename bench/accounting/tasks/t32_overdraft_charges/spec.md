# Ticket CA-207: Overdraft interest and fees at the end of the quarter

**From:** Current Accounts Operations

At the end of every quarter we charge overdraft interest and fees on our business current accounts. The figures still come from a spreadsheet that one colleague maintains. Please code the calculation for one account and one quarter.

- You get the closing balance that the account carried into the quarter, and the closing balance of every day on which something was booked. On all other days (weekends, days without bookings) the account stays at its last closing balance. Every calendar day of the quarter counts.
- Every customer has an agreed overdraft limit. For a day that closes overdrawn, the overdraft up to the limit bears the agreed rate. When the account is overdrawn by more than the limit, the part above the limit bears the higher rate; the part up to the limit stays at the agreed rate.
- Both rates are per year. We charge interest for actual days on a year of 360 days.
- The statement shows two interest amounts, one for the agreed overdraft and one for the excess. Each is worked out for the whole quarter and rounded once, commercially to the cent.
- For every day that closes over the limit we also charge the excess fee. The fees of one calendar month never come to more than the monthly cap.
- Days with a credit balance earn nothing, and they are not set off against the overdrawn days.

The limit, the two rates, the fee per day and the monthly cap are in the customer's terms. All amounts are in EUR.

Return the number of days that closed overdrawn, the number of days that closed over the limit, the two interest amounts, the fees, and the total charge.

## Examples
Both examples use these terms: limit 5,000.00, 9.50% up to the limit, 14.50% above it, fee 7.50 per day, at most 50.00 a month.

Example 1. Quarter 2025-01-01 to 2025-03-31. The account came into the quarter with 2,300.00. Closing balances:
- 2025-01-20: -1,800.00
- 2025-02-03: 650.00
- 2025-03-10: -4,200.00
- 2025-03-17: 1,100.00

Result: 21 days overdrawn, 0 days over the limit. Interest on the agreed overdraft 14.41, on the excess 0.00, fees 0.00, total 14.41. (14 days at 1,800.00 and 7 days at 4,200.00.)

Example 2. Quarter 2025-04-01 to 2025-06-30. The account came into the quarter with -1,200.00. Closing balances:
- 2025-04-07: 800.00
- 2025-05-12: -6,400.00
- 2025-05-14: -5,350.00
- 2025-05-16: -3,900.00
- 2025-05-19: 2,000.00

Result: 13 days overdrawn, 4 days over the limit. Interest on the agreed overdraft 10.27, on the excess 1.41, fees 30.00, total 41.68. (6 days at 1,200.00 in April; in May 2 days at 6,400.00, 2 days at 5,350.00 and 3 days at 3,900.00.)
