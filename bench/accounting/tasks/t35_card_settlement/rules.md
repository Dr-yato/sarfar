# t35 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | The fee on a sale is the sale × percent / 100, rounded to the cent, plus the fixed amount. | Ticket ("a percentage of the sale plus a fixed amount per sale", "the percentage part rounded … to the cent") | No |
| R2 | The rounding is half away from zero. | Ticket ("rounded commercially") | Mild: commercial rounding means half up. Two tests have a half cent (0.525, 0.245). |
| R3 | Each sale's fee is rounded on its own; the total fees are the sum of the rounded fees. | Ticket ("Each sale's fee is worked out on its own") | No |
| R4 | The minimum is compared with the whole fee (percentage part + fixed part). When the fee is lower, the fee is the minimum. | Ticket ("if the fee comes to less than the minimum, we charge the minimum") | No. Raising only the percentage part to the minimum would contradict "the fee". |
| R5 | A refund has fee 0.00, and the fee of the original sale is kept (no negative fee). | Ticket | No |
| R6 | A chargeback's amount is deducted, and its fee is the flat chargeback fee, with no percentage part and no minimum. | Ticket ("we charge the merchant the chargeback fee from the contract on top") | No |
| R7 | Balance = sales − refunds − chargebacks − all fees + the amount carried from earlier (0 or negative). | Ticket | No |
| R8 | A balance of 0 or more is paid out and nothing is carried. A negative balance gives payout 0.00 and is carried forward as it is. | Ticket | No |
| R9 | Sales, refunds and chargebacks are reported as positive totals; the fees total includes chargeback fees. | Ticket ("each as a positive figure", "the total fees"; public example 2) | No |
