# The blind check of round 5

Before the freeze, two subagents (one for t51 to t55, one for t56 to t60) got only what a model gets: the
ticket, the examples, the declarations and the card. They were told not to open the references or the hidden
tests. Each solved its tasks in both languages and listed every sentence that can be read in two ways.

## Result

Scored on the hidden tests, with the tickets as they stood before the changes below:

- Python: ten of ten tasks correct.
- SARFAR 0.91.1: every test correct but "amount as a JSON number", one in each task, which no SARFAR program
  can pass on this version (PLAN-ROUND5.md counts it against SARFAR). The first program for t53 did not
  compile; the checker repaired it without a change of logic, and it then had the same score.

## What was changed because of it

No test and no expected result was changed.

| Task | Before | Now |
|---|---|---|
| t53 | a new life "that has already run out on 31 December before the change takes effect" | adds "whatever the year of the schedule" |
| t53 | "a year before 1900 or after 2200" | "a year of the schedule before 1900 or after 2200" |
| t55 | the order of the request decided only between invoices of exactly the line's amount | "Wherever we go by due date, invoices with the same due date come in the order of the request" |
| t58 | a tip that is not allowed | adds "voided receipts included", as the declared rules have it |
| t59 | "and that day is at least six months after the due date" | "and the last day of the period is at least six months after the due date" |
| t51, t53, t54 | the Python declarations said "refused for a reason that no check above covers", a hint that SARFAR did not get | "Raise ValueError when the request must be refused", as in the other tasks |

## Noted and left as it is

- Both checkers wrote `match &value` in SARFAR once, which does not compile (SFR-E0032). The SARFAR card does
  not mention it. It was not added: the card is not to be improved from attempts at these tasks.
- The Python declarations import `ROUND_HALF_UP` only where a declared check uses it (t51, t54).
- `"1e2"`, whole numbers past 64 bits and percentages of more than 14 places are treated differently by the
  two languages. No test uses them.
