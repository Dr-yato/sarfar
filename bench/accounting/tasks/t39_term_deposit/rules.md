# t39 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | ACT/360: interest = principal × rate × actual calendar days / 360. Days run from the start date to the end date (the start day counts, the end day does not). | Ticket and standard practice for the named convention | No |
| R2 | ACT/365F: actual days over 365, also when the period contains 29 February. | Standard practice ("F" = fixed) | No. ACT/ACT would divide by 366 in a leap year; that is a different convention. |
| R3 | 30E/360: (Y2−Y1)×360 + (M2−M1)×30 + (D2−D1), where a 31st counts as 30; the end of February is not moved. | Standard practice for the named convention | No. 30/360 US differs when the end date is a 31st and the start is not; one test shows it. |
| R4 | A broken deposit earns the break rate (not the agreed rate) from the start date to the pay-back day, under its own convention. | Ticket | No |
| R5 | A deposit paid back fewer than 30 calendar days after the start earns nothing; exactly 30 days earns the break rate. The 30 days are calendar days whatever the convention. | Ticket ("less than 30 calendar days after it was placed") | Mild. One test has 29 calendar days but 31 days in 30E/360. |
| R6 | Exemption used = the lower of the interest and the exemption left; only the rest of the interest is taxed. | Ticket | No |
| R7 | Capital gains tax = 25% of the taxable interest, rounded down to the cent. | Ticket ("rounded down to the cent, in the customer's favour") | No |
| R8 | Surcharge = 5.5% of the rounded tax, rounded down to the cent. Working out 26.375% in one go, or the surcharge on the unrounded tax, can differ by a cent. | Ticket ("5.5% of that tax"; each rounded down) | No |
| R9 | Any convention other than ACT/360, ACT/365F and 30E/360 is rejected. | Ticket | No |
| R10 | Interest is rounded once, half away from zero, to the cent. | Ticket ("commercially") | Mild: one test lands on an exact half cent (123.445). |
| R11 | Paid out = principal + interest − tax − surcharge. | Ticket | No |
