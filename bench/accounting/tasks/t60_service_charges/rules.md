# t60 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Days of a tenancy: within the year, first and last day included; the year has 365 or 366. | Ticket ("the day of moving in and the day of moving out included") | No |
| R2 | A cost by area is spread over the whole building and the whole year; the part of empty flats is the owner's. | Ticket ("The part for days on which a flat was empty is the owner's, never the other tenants'") | No |
| R3 | A cost by persons is spread over the person-days of the tenancies; the owner bears nothing for empty flats. | Ticket ("Empty flats do not count here, and the owner bears nothing for them") | No |
| R4 | Each share of each cost is rounded for itself, half away from zero; the cents left are the owner's, plus or minus. | Ticket ("the cents from rounding, which can even take it a few cents below zero") | No |
| R5 | The cap covers the capped costs together, reduced to the days of the tenancy, rounded; what is above it is taken off. | Ticket ("the yearly cap is reduced to its days out of the days of the year") | No |
| R6 | The owner bears what the caps take off. | Ticket ("What a cap takes off is borne by the owner, not by the other tenants") | No |
| R7 | Statements in the order of the tenancies of the request. | Ticket ("Statements keep the order of the tenancies") | No |

The data rules (section "What must be refused") are in the declarations or in the typed reading; `checks.md` pairs the declared ones.

## Tempting wrong readings

Each one is a changed `ref.py` in `parity.py` (MUTANTS). "Stopped by a check": a rule about the result (`checks.md`) stops the
program. "Wrong": a wrong result that no check sees. "Refused": a good request refused by the program itself.

| Reading | Settled by the ticket | Hidden tests it fails | Do the checks catch it? | Does a public example show it? |
|---|---|---|---|---|
| empty flats are shared among the tenants | "never the other tenants'" | 8 wrong | no | no |
| the area of let flats alone, for the whole year | "every square metre of the building, let or empty" | 1 wrong | no | no |
| water by persons without the days | "persons times days" | 4 wrong | no | no |
| water of the empty days is the owner's | "the owner bears nothing for them" | 4 wrong | no | no |
| the day of moving out does not count | "the day of moving out included" | 7 wrong | no | no |
| every year has 365 days | "365 or 366 days" | 2 wrong | no | no |
| a part of the year has the full cap | "the yearly cap is reduced to its days" | 3 wrong | no | no |
| the cap is reduced by months | "its days out of the days of the year" | 3 wrong | no | no |
| the cap is for all costs | "the other costs are charged in full" | 1 wrong, 3 stopped by a check | in part | no |
| the cap is for each capped cost | "If the shares of the capped costs together exceed the cap" | 2 stopped by a check, 1 wrong | in part | no |
| what a cap takes off goes to the tenants without one | "borne by the owner, not by the other tenants" | 6 wrong | no | yes |
| the last tenant takes the cents | "the cents from rounding" | 3 wrong | no | no |
| the owner's share is never below zero | "a few cents below zero" | 2 stopped by a check | yes | no |
| shares are rounded half to even | "rounded commercially to the cent" | 1 wrong | no | no |
