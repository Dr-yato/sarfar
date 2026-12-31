# Ticket CR-061: Closing the cash register at the end of the day

**From:** Store Accounting

Each evening the shift leader counts the register and closes it. The system should work out what ought to be there, post small differences, and say how much goes to the bank.

You get the register, the day, the float in the drawer in the morning, the target for the float, the limit for differences, the receipts, the cash paid out during the day, and what was counted: the cash in the drawer, the total of the card terminal, and the vouchers.

- A receipt has the amount of the sales (negative for a refund), a tip, and one kind of payment: cash, card or voucher. A voided receipt counts nowhere.
- Cash receipts are settled in steps of 5 cents. What the customer owes on one receipt, sales and tip together, is rounded to the nearest 5 cents, for each receipt on its own; a cash refund is rounded the same way (12.33 back becomes 12.35). Card and voucher receipts are settled exactly. The day's cash rounding is what we took in cash less the exact amounts. It is reported on its own, not as a difference.
- The staff get all tips of the day in cash out of the drawer before it is counted, the tips paid by card too, to the cent. The card terminal total includes the tips paid by card.
- So the cash we expect is the float in the morning, plus the cash taken, less the cash paid out, less the tips handed to the staff. For cards we expect sales and tips, for vouchers the sales.
- The difference of a kind is what was counted less what was expected. Each kind is judged alone: a difference up to the limit, the limit included, is posted, and too much in one kind does not make up for too little in another.
- The surplus is the sum of the differences above zero. The shortage is the sum of those below zero, given as a positive amount. We post both; they are not set off.
- Cash above the target float goes to the bank, in 5-euro notes only: the largest multiple of 5 euros that leaves at least the target in the drawer. We go by the cash that was counted. If no more than the target is there, nothing goes to the bank. What stays is the float for the next day.

The closing shows expected, counted and difference for cash, card and voucher, in this order and always all three; then the day's sales without tips and before rounding, the tips, the cash rounding, surplus and shortage, the deposit, and the next float.

## What must be refused

The register is not closed, and the whole request is refused, when

- the difference of any kind, missing or too much, is above the limit;
- a tip is negative, or stands on a refund, on a receipt without sales, or on a voucher receipt, voided receipts included;
- an amount paid out is not above zero, or the cash counted, a float or the limit is negative;
- a receipt number occurs twice, voided receipts included;
- the data is bad: an amount that is not written as a string (a plain JSON number is refused), an amount finer than a cent, a currency other than EUR, an unknown field, a key written twice, a missing field, or a value of the wrong kind, such as an unknown kind of payment or a day that does not exist.

## Examples
Example 1. Float 200.00, target 200.00, limit 5.00. Receipts: cash 23.40 with a tip of 1.60, card 48.90, voucher 20.00. Counted: cash 222.40, card 48.90, vouchers 20.00.

Cash expected 200.00 + 25.00 - 1.60 = 223.40, difference -1.00; card and voucher agree. Sales 92.30, tips 1.60, rounding 0.00, surplus 0.00, shortage 1.00. Of the 222.40 counted, 20.00 go to the bank and 202.40 stay.

Example 2. Float 150.00, target 160.00, limit 5.00. Receipts: cash 12.32 and 7.99, card 30.10. Paid out 15.00 for flowers. Counted: cash 155.50, card 30.10, no vouchers.

Cash taken 12.30 and 8.00, expected 150.00 + 20.30 - 15.00 = 155.30, difference 0.20. Sales 50.41, rounding -0.01, surplus 0.20. No deposit; 155.50 stay.

Example 3. Float 100.00, limit 10.00, one cash receipt of 60.00. Counted: cash 148.00. 12.00 are missing, more than the limit: the request is refused.
