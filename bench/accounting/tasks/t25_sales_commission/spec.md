# Ticket SC-142: Quarterly commission statements for the sales team

**From:** Sales Controlling

We work out the sales reps' commission in a spreadsheet every quarter, and the returns keep going wrong. Please build the calculation for one rep's quarterly statement.

The commission plan:

- Commission is paid on the rep's net sales of the quarter (the net amounts of the invoices, without VAT). The rates work in bands, like tax brackets: 2% on the first 100,000.00, 3.5% on the part between 100,000.00 and 250,000.00, and 5% on everything above 250,000.00.
- The commission for one quarter is capped at 12,000.00.
- Commission is rounded commercially to the cent.

When a customer sends goods back, the rep loses the commission on them:

- A return of goods that were sold in the same quarter simply reduces that quarter's sales.
- For goods sold in an earlier quarter the commission has already been paid, so we claw it back. We work out what the commission of that earlier quarter would have been without the returned goods, under the same plan. The clawback is the difference between the commission that was paid and this recalculated commission. For each earlier quarter with returns you get the net sales its commission was last worked out on.

The cap limits what a rep can earn on a quarter's own sales. Clawbacks are deducted from the commission after that. We never ask a rep to pay money back: if there is more to deduct than the commission, the payout is 0.00 and the shortfall is carried forward to the next statement, where it is deducted in the same way. A shortfall brought forward from the last statement comes with the request.

Return the quarter's net sales (after returns of this quarter's goods), the commission on them, the total clawback, the payout, and the shortfall carried forward. All amounts are in EUR.

## Examples
Example 1. Quarter 2025-Q3; invoices of 80,000.00, 95,000.00 and 45,000.00; no returns; nothing brought forward.

Result: net sales 220,000.00; commission 6,200.00 (2,000.00 on the first 100,000.00 and 4,200.00 on the other 120,000.00); clawback 0.00; payout 6,200.00; carried forward 0.00.

Example 2. Quarter 2025-Q3; invoices of 60,000.00 and 30,000.00; nothing brought forward. Returns:
- 5,000.00 of goods sold in 2025-Q3;
- 20,000.00 of goods sold in 2025-Q2. The commission for 2025-Q2 was worked out on net sales of 110,000.00.

Result: net sales 85,000.00; commission 1,700.00; clawback 550.00 (2025-Q2 paid 2,350.00, and on 90,000.00 it would have been 1,800.00); payout 1,150.00; carried forward 0.00.
