# t14 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A payment on day P for an invoice due on day D bears interest for P − D days: the due date itself does not count, the day of payment does. | Ticket ("from the day after the due date up to and including the day the money reaches us") | No. The ticket fixes both ends, and public example 1 (2025-03-31 to 2025-04-30 = 30 days) shows it. German law (§§ 187, 188 BGB) counts the same way. |
| R2 | Interest is actual days / 365, also in leap years. | Ticket ("we use 365 in leap years too") | No. Two tests have a leap day inside the period; one (335 days in 2024) fails with /366. |
| R3 | A part payment lowers the balance that bears interest from the day after it arrives; the day it arrives still bears interest on the old balance. | Ticket ("reduces … from the day after it reaches us") | No |
| R4 | Money received on or before the due date lowers the balance before any interest starts. | Ticket ("Money received on or before the due date reduces it from the start") | No |
| R5 | Interest per invoice = Σ (balance × days at that balance) × rate / 100 / 365, rounded to the cent once per invoice. | Ticket ("round it once … Don't round … the stretches … separately") | No. One test gives 9.02 rounded once and 9.01 rounded per stretch. |
| R6 | An invoice paid late gets a fee of 40.00, once per invoice, however many instalments it had and even when its interest rounds to 0.00. | Ticket ("Every invoice that was paid late also gets the flat fee of €40.00, once per invoice"), § 288 (5) BGB | No |
| R7 | An invoice paid in full on or before its due date has 0 days late, 0.00 interest and 0.00 fee, but is still listed. | Ticket ("Return a line for each invoice"; "0 if it was paid in full by the due date") | No |
| R8 | Days are calendar days: leap days and year ends count. | Standard practice | No |
| R9 | "Commercially" means half away from zero. | Ticket, standard German usage | Mild. One test lands exactly on half a cent (750.00 × 73 days × 11.27% / 365 = 16.905); banker's rounding gives 16.90. |
| R10 | Days late = the date of the payment that completes the invoice − the due date (at least 0). The total = all interest + all fees. | Ticket | No |
