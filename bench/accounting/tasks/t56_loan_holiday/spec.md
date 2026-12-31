# Ticket LN-207: Repayment schedule with holidays and extra repayments

**From:** Customer Loans

For every loan we send the customer a schedule: what is due when, how much of it is interest, and what is left of the loan. The current tool cannot deal with payment holidays or extra repayments.

You get the loan, the yearly interest rate in percent, the agreed number of monthly instalments, the amount of the instalment, the first due date, the instalments for which we granted a holiday, and the extra repayments.

- Instalments fall due monthly on the day of the month of the first due date. In a month too short for that day, the instalment is due on the last day of the month; the month after goes back to the usual day.
- Interest of a month is one twelfth of the yearly rate on what is left of the loan before anything is paid on the due date, rounded commercially to the cent. It is charged from the first instalment on.
- An instalment pays interest first: interest set aside from earlier months and the interest of the month. What remains of it repays the loan. If it does not cover the interest, the uncovered part stays set aside.
- In a holiday month no instalment is paid. The month's interest is charged and set aside until later instalments pay it. It is not added to the loan, and we charge no interest on it.
- A holiday does not move the end of the loan: the holiday month counts as one of the agreed instalments.
- An extra repayment is paid on a due date, on top of the instalment, and also in a holiday month if the customer wishes. All of it repays the loan, even while interest is set aside. The instalment stays as agreed; the loan just ends sooner.
- The final instalment settles the rest: everything left of the loan and all interest due. This is the last agreed instalment, whatever amount that takes, or an earlier one if the agreed amount is enough to settle everything on that day. The schedule stops there. A holiday granted for a later month then has no effect.

The schedule has one line per month, holiday months included, then the total interest charged and the total paid with extra repayments.

## What must be refused

The whole request is refused, without a schedule, when

- the extra repayments whose due dates lie in the same calendar year come to more than 10% of the original loan;
- an extra repayment is not smaller than what is left of the loan after that day's instalment, or the loan is already settled by then: that is an early settlement, which is handled elsewhere;
- the loan, the instalment or an extra repayment is not above zero, the rate is not from 0 to 25, or there are not 2 to 480 instalments;
- there are more than three holidays, one is given twice, or one is not an instalment before the last agreed one;
- an extra repayment names no agreed instalment, or two name the same one;
- the data is bad: an amount or a decimal number that is not written as a string (a plain JSON number is refused), an amount finer than a cent, a currency other than EUR, an unknown field, a key written twice, a missing field, or a value of the wrong kind, such as text for a whole number or a day that does not exist.

## Examples
Example 1. Loan 1,000.00 at 12%, 4 instalments of 260.00, first due 2026-03-15, extra repayment of 80.00 with instalment 2.
- March: interest 10.00, repaid 250.00, left 750.00.
- April: interest 7.50, repaid 252.50 and 80.00 extra, left 417.50.
- May: interest 4.18, repaid 255.82, left 161.68.
- June, the last one: interest 1.62, payment 163.30, left 0.00.

Total interest 23.30, total paid 1,023.30.

Example 2. Loan 600.00 at 6%, 12 instalments of 250.00, first due 2026-09-01. The loan ends with the third: interest 3.00, 1.77 and 0.52, payments 250.00, 250.00 and 105.29. Total interest 5.29, total paid 605.29.

Example 3. Loan 5,000.00 at 4%, 24 instalments of 220.00, extra repayments of 300.00 with instalments 2 and 5 of the same year: 600.00 is more than 500.00, so the request is refused.
