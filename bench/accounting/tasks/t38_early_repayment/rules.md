# t38 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Total = balance + interest + compensation. | Ticket | No |
| R2 | Interest = balance × rate × days / 360, worked out on the full balance and rounded once. Repaying on the day of the last instalment gives 0 days. | Ticket (points 2 and the 30E/360 basis) | No |
| R3 | Days are counted 30E/360: (Y2−Y1)×360 + (M2−M1)×30 + (D2−D1), where a 31st counts as 30. The end of February is not changed. | Ticket ("30E/360 … a 31st counts as the 30th") | No. 30E/360 is a named market convention; the ticket also spells out its one rule. Actual days and 30/360 US both fail tests. |
| R4 | Compensation is charged only on the balance less the unused free amount, and on nothing (not a negative amount) when the free amount covers the balance. The interest of R2 is still on the full balance. | Ticket ("only on the part of the balance above it") | No |
| R5 | The legal rate is 1% when the end of the term is later than the repayment day plus one calendar year, and 0.5% otherwise. Exactly one year left is "one year or less". | Ticket ("more than one year … one year or less") | **Flag: yes.** Someone might measure the year as 365 days, which differs when the year contains 29 February. One test sits exactly on one calendar year over a leap day. |
| R6 | The compensation is the lower of the legal rate on the base and the interest on the base at the contract rate for the 30E/360 days from the repayment day to the end of the term (rounded to the cent). | Ticket (§502 BGB cap, "count the days as for the interest") | No |
| R7 | A repayment day before the last instalment, or on or after the end of the term, is rejected. | Ticket | No |
| R8 | A repayment day equal to the last instalment date is valid. | Ticket ("before the last instalment" is the reject case) | No |
| R9 | Rounding is half away from zero to the cent. | Ticket ("commercially") | Mild: commercial rounding means half up. Two tests land on an exact half cent. |
