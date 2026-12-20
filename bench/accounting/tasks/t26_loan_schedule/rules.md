# t26 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A month's interest = what is owed at the start of the month × annual rate / 12, rounded to the cent half away from zero, every month. The next month starts from the rounded figures. | Ticket ("Every month counts as one twelfth of a year"; "rounds each month's interest commercially to the cent") | Mild: "commercially" means half up. Two tests have an exact half cent in month 1. In one of them the exact value (81.005) is only reached when the division by 12 comes last; a monthly rate of 0.3333…% worked out first gives 81.00 in both languages. |
| R2 | The repayment part of an instalment is the instalment less the month's interest, and it reduces what is owed. | Ticket ("pays the month's interest first, and the rest of it repays the loan") | No |
| R3 | The last instalment is what is owed plus that month's interest. It is paid in the first month in which that sum is not more than the regular instalment. While the sum is more, a regular instalment is paid, also when the amount owed alone is below the instalment. | Ticket ("what is still owed plus that month's interest, and it is never more than a regular instalment") | No |
| R4 | An extra repayment is paid with that month's instalment and reduces what is owed after it. That month's interest is on the amount owed at the start of the month. The amount paid is the instalment plus the extra, and the repayment is the amount paid less the interest. The instalment of later months does not change. | Ticket ("paid together with a month's instalment and comes off the loan in full"; "Interest is charged … on what is owed at the start of that month") | No |
| R5 | A loan is rejected when an extra repayment is more than what is owed after that month's instalment. That includes an extra repayment in the month of the last instalment (nothing is owed after it) and one planned for a month after the loan is paid off. | Ticket ("more than what is still owed after that month's instalment, or is planned for a month in which the loan is already paid off") | No |
| R6 | A loan is rejected when the instalment is not higher than the first month's (rounded) interest. | Ticket ("not higher than the first month's interest") | No. No test has an instalment between the unrounded and the rounded interest. |
| R7 | The total interest is the sum of the monthly interest figures as rounded. | Ticket ("the total interest over the whole loan"), and standard practice: the total of a schedule is the sum of its lines | No |
| R8 | An extra repayment equal to what is owed after the instalment pays the loan off: that month is the last line, with 0.00 still owed. | Ticket (only "more than what is still owed" is rejected) | No |
| R9 | Months are numbered from 1, and the schedule ends with the line on which 0.00 is still owed. There is no line after it. | Ticket ("one line per month until the loan is paid off") | No |

**Flagged test (coordinator's note, 2026-12-14).** Hidden test 2 (24,301.50 at 4%) is flagged in
`meta.json`. The rule itself is not open: 24,301.50 x 4% / 12 is exactly 81.005, which rounds to 81.01.
But the test only fails for code that works out a monthly rate first and loses the exact half cent to
the precision of its number type. In the blind check an independent solver made exactly that mistake in
Python. It is a real numerical trap, and it bites both languages, so it stays; results are also reported
with this test left out.
