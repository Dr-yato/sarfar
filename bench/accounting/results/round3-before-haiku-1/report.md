| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t31_interest_accrual | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3344 / 9232 | $0.005 |
| t31_interest_accrual | sarfar | 5 | 3/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 11408 / 21041 | $0.012 |
| t32_overdraft_charges | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3593 / 4125 | $0.002 |
| t32_overdraft_charges | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 9460 / 12672 | $0.007 |
| t33_payment_batch | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3455 / 3663 | $0.002 |
| t33_payment_batch | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5593 / 8088 | $0.004 |
| t34_standing_orders | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3623 / 5512 | $0.003 |
| t34_standing_orders | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5756 / 15366 | $0.008 |
| t35_card_settlement | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3211 / 2552 | $0.001 |
| t35_card_settlement | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8465 / 4349 | $0.003 |
| t36_fx_orders | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3134 / 5858 | $0.003 |
| t36_fx_orders | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5274 / 9747 | $0.005 |
| t37_account_statement | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3497 / 3911 | $0.002 |
| t37_account_statement | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 7551 / 11209 | $0.006 |
| t38_early_repayment | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3032 / 4952 | $0.003 |
| t38_early_repayment | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 11034 / 12176 | $0.008 |
| t39_term_deposit | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3131 / 5712 | $0.003 |
| t39_term_deposit | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8791 / 15008 | $0.009 |
| t40_cash_reporting | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3032 / 2351 | $0.001 |
| t40_cash_reporting | sarfar | 5 | 4/5 | 1.00 | 4/5 | 1/5 | 3 | 0 | 4/5 | 1/5 | 5182 / 6776 | $0.004 |
| ALL holdout2 | python | 50 | 50/50 | 1.00 | 50/50 | 0/50 | 0 | 0 | 50/50 | 0/50 | 3305 / 4787 | $0.003 |
| ALL holdout2 | sarfar | 50 | 37/50 | 1.26 | 49/50 | 1/50 | 3 | 0 | 49/50 | 1/50 | 7851 / 11643 | $0.007 |

Total: 100 runs, 113 model calls, 557882 input + 821537 output tokens, $0.46 at API prices.
Models seen: {'claude-haiku-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout2 suite
- sarfar: all pass: 37; does not compile: 12; examples pass, hidden test silently wrong: 1
- python: all pass: 50

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0028 x6, E0006 x3, E0039 x2, E0008 x2, E0030 x1, E0043 x1

## Hidden tests failed in the final attempt
- t40_cash_reporting sarfar: 30-day window over February 2024: 02-01 to 03-01 is inside (30 days with the 29th), 02-01 to 03-02 is not [wrong] 1/5 runs
- t40_cash_reporting sarfar: 7-day window: 03-01 and 03-08 are eight days, not linked (counting days between as at most 7 would link them) [wrong] 1/5 runs
- t40_cash_reporting sarfar: a 1-day window links only same-day deposits [wrong] 1/5 runs
