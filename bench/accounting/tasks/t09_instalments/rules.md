# t09 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Down payment = total × percent / 100, rounded commercially to the cent, due on the start date. No line when the percent is 0. | Ticket | No |
| R2 | The instalments share total − down payment. | Ticket ("the rest") | No |
| R3 | Each instalment = the rest / count, rounded down to the cent. | Ticket ("round the instalment down to the cent") | No |
| R4 | All cents left over go on the first instalment; the others are equal. Not spread one per instalment, not on the last. | Ticket ("put any cents left over on the first instalment") | No |
| R5 | Instalment i (from 1) is due i months after the start date. | Ticket ("one month after the start date, and the next ones every month after that") | No |
| R6 | The due day is always the start date's day of the month, or the last day of a month that is too short; it is worked out from the start date each time, so a short month does not shift later dates. | Ticket ("always on the same day of the month as the start date … the month after goes back to the usual day") | Mild. Bond markets have an end-of-month convention (a start on the last day of a month stays on the last day). The ticket rules it out by saying "same day of the month"; two tests (start 30 Nov, start 29 Feb) would differ under it. |
| R7 | February has 29 days in leap years (Gregorian rules). | Standard practice | No |
| R8 | Months roll over into the next year. | Standard practice | No |
| R9 | A plan is rejected when the regular (rounded-down) monthly instalment is below 25.00; exactly 25.00 is allowed. The down payment is not an instalment. | Ticket ("only when every monthly instalment comes to at least 25.00") | No |
| R10 | A plan with fewer than 1 or more than 60 instalments is rejected; 1 and 60 are allowed. | Ticket ("plans of 1 to 60 monthly instalments") | No |
| R11 | Commercial rounding is half away from zero. | Standard practice | Mild. Banker's rounding fails one test. |
