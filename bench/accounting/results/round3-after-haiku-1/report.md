| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t31_interest_accrual | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6671 / 15653 | $0.008 |
| t32_overdraft_charges | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 9005 / 9526 | $0.006 |
| t33_payment_batch | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6770 / 7222 | $0.004 |
| t34_standing_orders | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 9141 / 11875 | $0.007 |
| t35_card_settlement | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 12087 / 4323 | $0.004 |
| t36_fx_orders | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6453 / 9904 | $0.005 |
| t37_account_statement | sarfar | 5 | 3/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 12836 / 11207 | $0.007 |
| t38_early_repayment | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6366 / 5301 | $0.003 |
| t39_term_deposit | sarfar | 5 | 3/5 | 1.00 | 3/5 | 2/5 | 2 | 0 | 3/5 | 2/5 | 6461 / 6306 | $0.004 |
| t40_cash_reporting | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 12178 / 8469 | $0.006 |
| ALL holdout2 | sarfar | 50 | 38/50 | 1.22 | 48/50 | 2/50 | 2 | 0 | 48/50 | 2/50 | 8797 / 8978 | $0.005 |

Total: 50 runs, 61 model calls, 439866 input + 448942 output tokens, $0.27 at API prices.
Models seen: {'claude-haiku-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout2 suite
- sarfar: all pass: 38; does not compile: 10; examples pass, hidden test silently wrong: 2
- python: 

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0006 x9, E0039 x5, E0030 x1, E0028 x1

## Hidden tests failed in the final attempt
- t39_term_deposit sarfar: 30E/360 deposit paid back on 2025-03-02 after 29 calendar days (31 days in 30E/360): no interest [wrong] 1/5 runs
- t39_term_deposit sarfar: ACT/360 over February 2024: 29 days [wrong] 1/5 runs
