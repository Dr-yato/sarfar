# t22 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | The service period counts both the start and the end day: days = end − start + 1. | Ticket ("both days are included") | No |
| R2 | A month's share = invoice × (days of the period in that month) / (days in the period). Months are weighted by their actual days, not equal twelfths. | Ticket ("by days … a 31-day month gets a little more than a 30-day month") | No |
| R3 | Each share is rounded once, from the unrounded share, half away from zero to the cent. A daily rate is not rounded first. | Ticket ("Round each month's share commercially to the cent") | Mild: "commercially" means half up; half-even fails one test. Rounding a daily rate first is not "rounding the month's share". |
| R4 | The last month gets the invoice (or the revenue, after a cancellation) less the earlier months, not its own share. Running totals are not rounded. | Ticket ("the last month … gets what is left after the earlier months") | No |
| R5 | After a cancellation, unused days = end date − last service day; refund = invoice × unused days / period days, rounded half away from zero to the cent. Last service day = end date gives no refund. | Ticket ("served up to and including that day", "refund the unused days … pro rata", "commercially") | No. Computing the refund as invoice − rounded served share differs only on an exact half cent, which no test has. |
| R6 | After a cancellation the months before the month of the last service day keep their normal share; that month gets revenue − earlier months; later months are not listed. | Ticket | No |
| R7 | Revenue after a cancellation = invoice − refund, so months + refund = invoice. | Ticket | No |
| R8 | A last service day on a month end ends the schedule with that month. | Ticket and R6 | No |
| R9 | Days are calendar days, with leap years. | Standard practice | No |
