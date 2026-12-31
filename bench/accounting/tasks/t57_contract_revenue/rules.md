# t57 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | The price is earned evenly over calendar days, first and last day included. | Ticket ("the first and the last day included") | No |
| R2 | What is earned from the first day of the terms to a day is rounded; a month is the difference of two such figures. | Ticket ("The revenue of a period is the difference between two such figures") | No |
| R3 | A change leaves what was earned to the day before it; the rest plus the amount added is earned from its first day to the new last day, with the rounding starting afresh. | Ticket ("What was earned up to the day before the change stays as it was posted") | No |
| R4 | Billed: the price on the first day, each change on its first day. Deferred = billed less earned, fee and refund. | Ticket ("A change that starts in a later month is not yet in the deferred amount") | No |
| R5 | A cancellation: the last day of service is earned; the refund is the percentage of what is then not earned, rounded; the rest is a fee of that month. | Ticket ("Of what is then not earned, the customer gets back the agreed percentage") | No |
| R6 | One line for every calendar month from the start to the last day of service, months earning 0.00 included, none after it. | Ticket ("months in which only part of the days fall included, and none after that") | No |
| R7 | A change that takes away more than the rest on its first day is refused; exactly the rest is in order. | Ticket ("a change takes away more than what is not yet earned on its first day") | Mild: "on its first day" is before that day is earned, as the rule on changes says ("up to the day before the change"); example 3 shows it. |

The data rules (section "What must be refused") are in the declarations or in the typed reading; `checks.md` pairs the declared ones.

## Tempting wrong readings

Each one is a changed `ref.py` in `parity.py` (MUTANTS). "Stopped by a check": a rule about the result (`checks.md`) stops the
program. "Wrong": a wrong result that no check sees. "Refused": a good request refused by the program itself.

| Reading | Settled by the ticket | Hidden tests it fails | Do the checks catch it? | Does a public example show it? |
|---|---|---|---|---|
| a change restates the revenue from the first day (catch-up) | "we never restate it" | 7 wrong, 3 stopped by a check | in part | no |
| each month is rounded for itself, the last takes the rest | "and not single months" | 8 wrong | no | yes |
| days are counted without the last day | "the first and the last day included" | 19 wrong | no | yes |
| the first day of a change still has the old terms | "earned evenly from the first day of the change" | 9 wrong, 1 refused | no | no |
| the last day of service is not earned | "a last day of service, which is still earned" | 7 wrong | no | yes |
| the refund is a share of the price | "Of what is then not earned" | 4 stopped by a check, 3 wrong | in part | yes |
| all changes count as billed from the start | "A change that starts in a later month is not yet in the deferred amount" | 7 wrong | no | no |
| a reduction is compared with the price | "more than what is not yet earned on its first day" | 2 stopped by a check | yes | yes |
| a reduction of exactly the rest is refused | "exactly that is in order" | 1 refused | no | no |
| months without revenue are left out | "one line for each calendar month from the first day to the last day of service" | 1 stopped by a check | yes | no |
| the refund is rounded half to even | "rounded commercially to the cent" | 1 wrong | no | no |
| the schedule runs to the agreed end after a cancellation | "none after that" | 5 wrong | no | yes |
