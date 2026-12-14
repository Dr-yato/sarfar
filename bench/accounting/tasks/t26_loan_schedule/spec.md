# Ticket TR-73: Repayment schedules for our bank loans

**From:** Treasury

We finance machines and vehicles with annuity loans from our banks. Accounting needs the repayment schedule of each loan, so that every month the interest can be posted as an expense and the rest of the payment against the loan. So far we have typed in the banks' schedules by hand. Please calculate them instead.

This is how our banks do it:

- The contract gives the loan amount, the nominal interest rate per year and the fixed monthly instalment.
- Interest is charged every month on what is owed at the start of that month. Every month counts as one twelfth of a year, whatever its length. The bank rounds each month's interest commercially to the cent.
- The instalment pays the month's interest first, and the rest of it repays the loan.
- The instalment is the same every month. Only the last one is different: it is what is still owed plus that month's interest, and it is never more than a regular instalment.
- Some contracts allow extra repayments. An extra repayment is paid together with a month's instalment and comes off the loan in full. The instalment does not change, so the loan is paid off earlier.

Please reject a loan when the schedule cannot be right: when the instalment is not higher than the first month's interest (the loan would never be repaid), and when an extra repayment is more than what is still owed after that month's instalment, or is planned for a month in which the loan is already paid off.

Return one line per month until the loan is paid off: the number of the month (starting at 1), the amount paid (the instalment plus any extra repayment), the interest, the repayment (everything paid that is not interest), and what is still owed after the payment. Then return the total interest over the whole loan. All amounts are in EUR.

## Examples
Example 1. Loan 6,000.00 at 4.8% a year, instalment 1,520.00, no extra repayments.

Result:
- month 1: paid 1,520.00, interest 24.00, repayment 1,496.00, still owed 4,504.00;
- month 2: paid 1,520.00, interest 18.02, repayment 1,501.98, still owed 3,002.02;
- month 3: paid 1,520.00, interest 12.01, repayment 1,507.99, still owed 1,494.03;
- month 4: paid 1,500.01, interest 5.98, repayment 1,494.03, still owed 0.00.

Total interest 60.01.

Example 2. Loan 9,000.00 at 5.4% a year, instalment 1,850.00, extra repayment of 2,000.00 in month 2.

Result:
- month 1: paid 1,850.00, interest 40.50, repayment 1,809.50, still owed 7,190.50;
- month 2: paid 3,850.00, interest 32.36, repayment 3,817.64, still owed 3,372.86;
- month 3: paid 1,850.00, interest 15.18, repayment 1,834.82, still owed 1,538.04;
- month 4: paid 1,544.96, interest 6.92, repayment 1,538.04, still owed 0.00.

Total interest 94.96.
