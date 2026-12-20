# t11 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A receipt that is not in EUR is converted with the claim's rate (amount × rate) and rounded to the cent, half away from zero, receipt by receipt. Every limit is then applied to the EUR amount. | Ticket ("receipt by receipt, rounded commercially"; "every limit below is in EUR and is applied to the EUR amounts") | Mild: "commercially" means half up. One test has three receipts that each land exactly on a half cent. |
| R2 | A line without a receipt is paid as normal when its EUR amount is 10.00 or less, and gets nothing when it is more. A refused line plays no part in the meal or hotel limits. | Ticket ("counts only if it is for no more than €10.00, and is then treated like any other line. Above that we pay nothing for it.") | No. One test sits on exactly 10.00, which the ticket's wording covers. |
| R3 | Mileage is paid at 0.30 EUR per km. The missing-receipt rule does not apply to it. | Ticket ("There is no receipt for mileage.") | No |
| R4 | The accepted meal lines of one day are added up and paid up to 40.00. Each day has its own limit, whatever the order of the lines. | Ticket ("at most €40.00 of meals per day"; "allowance that is not used on one day … cannot be used for another") | No |
| R5 | A hotel bill is paid up to 150.00 × its number of nights. Each bill has its own limit. | Ticket ("at most €150.00 per night. A hotel bill says how many nights it covers"; "… or in one hotel, cannot be used for another") | No |
| R6 | Other lines are paid in full. | Ticket | No |
| R7 | Every claim needs `manager`. A paid amount strictly over 500.00 adds `department_head`, and strictly over 2,500.00 adds `finance_director`. The amount paid decides, not the amount claimed. | Ticket ("more than €500.00"; "What counts is the amount we pay") | Mild. "More than" is strict, but some policies mean "from". One test pays exactly 500.00. |
| R8 | Not paid = the EUR value of all lines (mileage at 0.30 per km) − the amount paid. | Ticket ("the amount claimed that we do not pay") | No |
