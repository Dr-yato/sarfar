| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t31_interest_accrual | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3323 / 2678 | $0.031 |
| t31_interest_accrual | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5469 / 3615 | $0.042 |
| t32_overdraft_charges | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3570 / 1728 | $0.022 |
| t32_overdraft_charges | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5700 / 2673 | $0.033 |
| t33_payment_batch | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3434 / 1443 | $0.019 |
| t33_payment_batch | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 7363 / 2205 | $0.035 |
| t34_standing_orders | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3602 / 1770 | $0.022 |
| t34_standing_orders | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 9485 / 4858 | $0.070 |
| t35_card_settlement | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3188 / 1277 | $0.017 |
| t35_card_settlement | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5312 / 1240 | $0.018 |
| t36_fx_orders | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3112 / 2085 | $0.025 |
| t36_fx_orders | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6505 / 2176 | $0.033 |
| t37_account_statement | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3474 / 1476 | $0.019 |
| t37_account_statement | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5598 / 2306 | $0.029 |
| t38_early_repayment | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3010 / 1681 | $0.021 |
| t38_early_repayment | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 10673 / 2912 | $0.057 |
| t39_term_deposit | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3109 / 2471 | $0.029 |
| t39_term_deposit | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 10993 / 3450 | $0.063 |
| t40_cash_reporting | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3011 / 993 | $0.014 |
| t40_cash_reporting | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5160 / 1962 | $0.025 |
| ALL holdout2 | python | 50 | 50/50 | 1.00 | 50/50 | 0/50 | 0 | 0 | 50/50 | 0/50 | 3283 / 1760 | $0.022 |
| ALL holdout2 | sarfar | 50 | 40/50 | 1.20 | 50/50 | 0/50 | 0 | 0 | 50/50 | 0/50 | 7226 / 2740 | $0.041 |

Total: 100 runs, 110 model calls, 525493 input + 225042 output tokens, $3.11 at API prices.
Models seen: {'claude-sonnet-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout2 suite
- sarfar: all pass: 40; does not compile: 9; wrong result on an example: 1
- python: all pass: 50

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0006 x7, E0048 x6, E0040 x2, E8937 x1, E4610 x1, E6853 x1

## Hidden tests failed in the final attempt
