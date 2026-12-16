# t31 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A movement changes the interest-bearing balance from its value date on: the value date itself already counts with the new balance. | Ticket ("earns interest from its value date on", "stops earning from its value date on") | No |
| R2 | The first and the last day of the period both earn interest, so the last stretch runs to the first day after the period. A quarter from 1 January to 31 March has 90 actual days (91 in a leap year). | Ticket ("the first day and the last day of the period both earn interest") | No |
| R3 | The rate of a day is the rate with the latest `valid_from` on or before that day. Older rates are superseded, a rate valid from the first day of the period applies to the whole period, and a rate that starts after the period is not used. | Ticket ("each rate with the first day it applies", "goes back several years", "may already hold a rate for a later period") | No |
| R4 | `ACT/365`: actual days over 365, also in a leap year. `ACT/360`: actual days over 360. | Ticket | No. The ticket says "in leap years too". |
| R5 | `30E/360`: days from date a to date b = 360 x years + 30 x months + (day of b, at most 30) - (day of a, at most 30), over 360. February is not lengthened on its own; it comes to 30 days because the count runs to 1 March. | Ticket ("every month counts as 30 days", "the 31st of a month counts as the 30th", "count from one value date or rate date to the next") and standard practice (Eurobond basis) | Mild. A movement valued on the last day of February would differ under the German 30/360 variant (28 February counts as the 30th); no test has one. |
| R6 | Interest = the sum over the stretches of balance x rate x days / (100 x basis), added up exactly and rounded once, half away from zero, to the cent. | Ticket ("added up without rounding and is rounded once, commercially to the cent") | Mild: "commercially" means half up. One test has an interest of exactly half a cent. |
| R7 | Movements are applied by value date, whatever their order in the list. Movements with the same value date are added together. | Ticket ("the value dates can be out of order", "several movements with the same value date") | No |
| R8 | A convention other than the three is rejected. | Ticket ("reject anything else") | No |
| R9 | Closing balance = opening balance + all movements + interest. | Ticket ("credited on top of the balance at the end of the period") | No |
| R10 | `interest_days` is the day count of the whole period by the convention: actual days for the ACT conventions, 90 for a quarter and 360 for a year on 30E/360. | Ticket ("the number of interest days in the period (counted by the convention)") | No |
