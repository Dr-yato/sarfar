# Ticket PAY-208: Per diem allowances for business trips

**From:** Payroll

Employees get a per diem for their meals on business trips. Payroll works it out by hand from the travel times on the trip report, and we get it wrong too often. Please calculate it. Our travel policy follows the tax rules:

- A trip that starts and ends on the same calendar day earns the reduced rate if the employee was away from home for more than 8 hours. Otherwise it earns nothing.
- On a trip over several calendar days, the day of departure and the day of return each earn the reduced rate, however many hours of them the trip takes. Every day in between earns the full rate.
- The rates depend on the country of the trip, so each trip comes with its full-day rate and its reduced rate.
- When the employee was given a meal (by the hotel, a customer or at a conference), we cut that day's allowance: by 20% of the full-day rate for a breakfast, and by 40% of the full-day rate for a lunch and for a dinner. The cut is always taken from the full-day rate, also on a day that earns the reduced rate. Round each cut commercially to the cent.
- An allowance cannot go below zero. If the cuts are more than a day's allowance, that day gets nothing, and the rest of the trip is not affected.

Return the allowance for each calendar day of the trip, from the day of departure to the day of return, and then the total for the trip. All amounts are in EUR.

## Examples
Example 1. Full-day rate 28.00, reduced rate 14.00. Departure 2025-05-12 06:30, back 2025-05-14 19:10. Meals given: breakfast and lunch on 2025-05-13.

Result: 14.00, 11.20, 14.00; total 39.20.

Example 2. Full-day rate 28.00, reduced rate 14.00. Departure 2025-06-03 07:15, back 2025-06-03 18:40. No meals given.

Result: 14.00; total 14.00.
