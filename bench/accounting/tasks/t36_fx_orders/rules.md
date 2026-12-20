# t36 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Buy (the customer buys foreign currency): customer rate = mid × (1 − 1.50%). Sell: customer rate = mid × (1 + 1.00%). Rates are foreign units per EUR. | Ticket ("the mid rate less 1.50%", "the mid rate plus 1.00%") | No. Dividing (mid / 1.015) or swapping the sides contradicts the ticket. |
| R2 | Rounding is half away from zero, for the rate and for the amounts. | Ticket ("commercially") | Mild: commercial rounding means half up. Two tests sit on a half (rate 1.09585, JPY 599,680.5). |
| R3 | The customer rate is rounded to four decimal places before it is used, and the order is priced with the rounded rate. | Ticket | No |
| R4 | Foreign amount named: EUR = foreign / customer rate, rounded to the cent. | Ticket ("we work out the other one at the customer rate"), rates quoted as foreign units per EUR | No |
| R5 | EUR amount named: foreign = EUR × customer rate, rounded to the minor unit of the foreign currency (whole yen for JPY). | Ticket | No |
| R6 | Margin = the order's EUR amount compared with foreign / mid rate rounded to the cent: for a buy, EUR − mid value; for a sell, mid value − EUR. | Ticket ("the difference between its EUR amount and the value of its foreign amount at the mid rate, rounded to the cent") | No. Rounding the mid value or not gives the same fee, because the fee is in cents. |
| R7 | Fee = 5.00 − margin when the margin is below 5.00, otherwise 0.00. A margin of exactly 5.00 costs nothing. The total is the sum of the fees. | Ticket ("at least EUR 5.00", "the customer pays the rest") | No |
| R8 | An order in a currency without a mid rate rejects the whole batch, wherever it is in the batch. | Ticket | No |
