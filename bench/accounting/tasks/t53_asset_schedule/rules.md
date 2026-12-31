# t53 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | First month: the month of purchase up to the 15th, else the month after. | Ticket ("on or before the 15th") | No |
| R2 | Accumulated depreciation = (cost − residual) × months gone / life, rounded half away from zero; a year's depreciation is a difference of two accumulated amounts. Nothing below the residual value. | Ticket ("Round the depreciation accumulated from the start") | No |
| R3 | A change of life takes effect on 1 January of the year of the decision. Months gone by then count against the new life; the rounded book value less residual is spread over the rest, accumulated and rounded afresh. In the year of purchase no month has gone. | Ticket | No |
| R4 | A change decided after the year of the schedule is not used. | Ticket ("does not affect it yet") | No |
| R5 | Sold in the year: depreciation up to the month before the sale; disposal = book value then; gain or loss = proceeds − disposal. Sold later: no gain or loss. | Ticket | No |
| R6 | One row for each asset owned on at least one day of the year, in the order of the request; fully depreciated ones included. Bought in the year: opening 0, addition = cost. | Ticket | No |
| R7 | Totals of the five columns. | Ticket | No |
| R8 | Refused by the program: a new life not longer than the months gone by on 31 December before the change takes effect, for every asset of the request. | Ticket ("has already run out", "also when the asset would not be on the schedule") | No: with exactly the months gone it has run out. |
| R9 | Refused by the declarations: the other rules of "What must be refused". | Ticket | No |

`for_year` may be 1900 to 2200 (R1 of `checks.md`), which keeps both date types in range; the ticket names it.

## Tempting readings, tried as mutated references

All pass the public examples, except where noted. "Caught" means that a rule of `checks.md` stops it.

| Reading | Hidden tests that notice | Caught by a rule? |
|---|---|---|
| bought on the 15th counts from the month after | 1 wrong | no |
| a rounded monthly amount times the months | 7 wrong | no |
| a year's depreciation rounded by itself | 3 wrong | no |
| the new life is the months that remain | 6 wrong | no |
| the change works back to the start | 7 wrong | no |
| the change works from the month of the decision | 8 wrong | no |
| a change decided after the year is used | 2 wrong | no |
| after a change, go on from the exact book value | 1 wrong | no |
| fully depreciated assets are left out | 5 wrong | no |
| a gain or loss for a sale after the year | 2 | yes, E6 |
| assets sold before the year stay on | 2 wrong | no |
| a new life is checked only when it takes effect | 1 wrong | no |
| a new life that ends exactly then is accepted | 1 wrong | no |
| banker's rounding | 1 wrong | no |
| the month of the sale is depreciated | 5 wrong; public example 2 shows it too | no |
| no depreciation in the year of the sale | 4 wrong; public example 2 shows it too | no |
| the residual value is ignored | 6 wrong, 1 caught; public example 1 shows it too | partly, E4 |
