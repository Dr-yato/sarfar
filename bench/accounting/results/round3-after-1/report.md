| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t31_interest_accrual | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6648 / 2890 | $0.036 |
| t32_overdraft_charges | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6879 / 2291 | $0.030 |
| t33_payment_batch | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8428 / 2366 | $0.038 |
| t34_standing_orders | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6913 / 2339 | $0.031 |
| t35_card_settlement | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6490 / 1277 | $0.020 |
| t36_fx_orders | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6431 / 1989 | $0.027 |
| t37_account_statement | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6777 / 2223 | $0.029 |
| t38_early_repayment | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8356 / 1598 | $0.031 |
| t39_term_deposit | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6440 / 1942 | $0.026 |
| t40_cash_reporting | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6340 / 1713 | $0.024 |
| ALL holdout2 | sarfar | 50 | 48/50 | 1.04 | 50/50 | 0/50 | 0 | 0 | 50/50 | 0/50 | 6970 / 2063 | $0.029 |

Total: 50 runs, 52 model calls, 348531 input + 103163 output tokens, $1.46 at API prices.
Models seen: {'claude-sonnet-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout2 suite
- sarfar: all pass: 48; does not compile: 2
- python: 

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0006 x1, E0048 x1, E0008 x1

## Hidden tests failed in the final attempt
