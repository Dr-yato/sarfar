| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t23_bank_reconciliation | sarfar | 5 | 4/5 | 1.00 | 4/5 | 1/5 | 1 | 0 | 4/5 | 1/5 | 5295 / 3397 | $0.051 |
| ALL holdout | sarfar | 5 | 4/5 | 1.00 | 4/5 | 1/5 | 1 | 0 | 4/5 | 1/5 | 5295 / 3397 | $0.051 |

Total: 5 runs, 5 model calls, 26476 input + 16988 output tokens, $0.26 at API prices.
Models seen: {'claude-sonnet-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout suite
- sarfar: all pass: 4; examples pass, hidden test silently wrong: 1
- python: 

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
none

## Hidden tests failed in the final attempt
- t23_bank_reconciliation sarfar: reference to an invoice that is not open: left for us even though the amount fits another invoice [wrong] 1/5 runs
