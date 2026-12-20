# Ticket HR-140: Work out what we pay on a travel expense claim

**From:** HR, Travel Desk (with Finance)

We check travel expense claims against travel policy TP-2 by hand, and mistakes keep slipping through. Please calculate the payout from the lines of a claim. The policy says:

- **Foreign receipts.** A claim has one exchange rate for the trip, which is on the claim form: EUR for 1 unit of the foreign currency. Convert each foreign receipt to EUR with it, receipt by receipt, rounded commercially to the cent. Every limit below is in EUR and is applied to the EUR amounts.
- **Missing receipts.** A line without a receipt counts only if it is for no more than €10.00, and is then treated like any other line. Above that we pay nothing for it.
- **Meals.** We pay at most €40.00 of meals per day of the trip.
- **Hotel.** We pay at most €150.00 per night. A hotel bill says how many nights it covers.
- **Mileage.** Use of a private car is paid at €0.30 per km. There is no receipt for mileage.
- **Everything else** (train, flight, taxi, parking) is paid in full.

The limits are per day and per night: allowance that is not used on one day, or in one hotel, cannot be used for another.

Every claim is approved by the employee's line manager. If we pay out more than €500.00, the department head must approve as well, and if we pay out more than €2,500.00, so must the finance director. What counts is the amount we pay, not the amount claimed.

Return the amount we pay, the amount claimed that we do not pay, and the approvals needed: `manager`, then `department_head`, then `finance_director`, as needed.

## Examples
Example 1. A day trip, no foreign receipts:
- day 1, meal, EUR 28.50, receipt
- day 1, meal, EUR 18.00, receipt
- day 1, other (train), EUR 89.90, receipt
- day 1, other (taxi), EUR 9.00, no receipt
- day 1, mileage, 46 km

Result: we pay 152.70 and do not pay 6.50. Approvals: manager.

Example 2. A trip to the US, rate 0.92:
- day 1, hotel, 3 nights, USD 540.00, receipt
- day 1, other (taxi), USD 35.00, no receipt
- day 2, meal, USD 30.00, receipt
- day 3, other (rebooking fee), EUR 120.00, receipt

Result: we pay 597.60 and do not pay 79.00. Approvals: manager, department_head.
