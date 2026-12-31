# t56 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Instalment n is due n - 1 months after the first due date, or on the last day of a shorter month; the day is always taken from the first date. | Ticket ("the month after goes back to the usual day") | No |
| R2 | Interest = balance before any payment of the day x rate / 12, half away from zero to the cent; an extra repayment lowers it from the next month. | Ticket ("on what is left of the loan before anything is paid on the due date") | No |
| R3 | An instalment pays the interest set aside and that of the month first, then the loan; what it does not cover stays set aside. | Ticket ("If it does not cover the interest, the uncovered part stays set aside") | No |
| R4 | In a holiday month nothing is paid; the interest is set aside, is not part of the balance, and bears no interest. | Ticket ("It is not added to the loan, and we charge no interest on it") | No |
| R5 | A holiday month counts as one of the agreed instalments. | Ticket ("A holiday does not move the end of the loan") | No |
| R6 | An extra repayment goes to the loan in full, also in a holiday month and while interest is set aside; the instalment stays as agreed. | Ticket ("All of it repays the loan, even while interest is set aside") | No |
| R7 | The last agreed instalment settles everything, larger or smaller than agreed; an earlier one does when the agreed amount is enough. No line follows. Later holidays have no effect. | Ticket ("whatever amount that takes, or an earlier one if the agreed amount is enough") | No |
| R8 | Extra repayments with due dates in one calendar year: at most 10% of the original loan, exactly 10% is in order. | Ticket ("in the same calendar year come to more than 10% of the original loan") | No |
| R9 | An extra repayment as large as what is left after the instalment of the day, or after the end of the loan, is refused. | Ticket ("is not smaller than what is left of the loan after that day's instalment, or the loan is already settled by then") | No |

The data rules (section "What must be refused") are in the declarations or in the typed reading; `checks.md` pairs the declared ones.

## Tempting wrong readings

Each one is a changed `ref.py` in `parity.py` (MUTANTS). "Stopped by a check": a rule about the result (`checks.md`) stops the
program. "Wrong": a wrong result that no check sees. "Refused": a good request refused by the program itself.

| Reading | Settled by the ticket | Hidden tests it fails | Do the checks catch it? | Does a public example show it? |
|---|---|---|---|---|
| holiday interest is added to the loan | "It is not added to the loan" | 7 stopped by a check | yes | no |
| interest is charged on the interest set aside | "we charge no interest on it" | 8 wrong | no | no |
| a holiday moves the end by a month | "the holiday month counts as one of the agreed instalments" | 6 stopped by a check | yes | no |
| an extra repayment pays the interest set aside first | "All of it repays the loan, even while interest is set aside" | 3 stopped by a check | yes | no |
| each due date from the one before (31, 28, 28) | "the month after goes back to the usual day" | 5 wrong | no | no |
| the 10% limit counts years of the loan | "in the same calendar year" | 1 refused, 1 wrong | no | no |
| the 10% limit is for each extra repayment | "in the same calendar year come to more than 10%" | 1 wrong | no | yes |
| the 10% limit is on what is left of the loan | "10% of the original loan" | 5 refused | no | yes |
| an extra repayment lowers this month's interest | "before anything is paid on the due date" | 7 wrong | no | yes |
| the last instalment is never above the agreed one | "whatever amount that takes" | 8 stopped by a check | yes | no |
| an uncovered interest makes the repayment negative | "the uncovered part stays set aside" | 2 stopped by a check | yes | no |
| an extra repayment after the end is ignored | "or the loan is already settled by then" | 1 stopped by a check | yes | no |
| an extra repayment may settle the loan | "is not smaller than what is left of the loan" | 1 wrong | no | no |
| interest is rounded half to even | "rounded commercially to the cent" | 3 wrong | no | yes |
