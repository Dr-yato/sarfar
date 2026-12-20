| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t21_payroll_net_pay | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4852 / 1167 | $0.017 |
| t22_deferred_revenue | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6147 / 3013 | $0.041 |
| t23_bank_reconciliation | sarfar | 5 | 1/5 | 1.00 | 1/5 | 4/5 | 4 | 0 | 1/5 | 4/5 | 5131 / 3561 | $0.041 |
| t24_withholding_tax | sarfar | 5 | 4/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 7300 / 1643 | $0.032 |
| t25_sales_commission | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5293 / 1709 | $0.023 |
| t26_loan_schedule | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6655 / 2047 | $0.032 |
| t27_fx_revaluation | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 7181 / 2947 | $0.042 |
| t28_inventory_fifo | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5033 / 2611 | $0.032 |
| t29_per_diem | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6157 / 2573 | $0.037 |
| t30_refund_allocation | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6894 / 2114 | $0.034 |
| ALL holdout | sarfar | 50 | 40/50 | 1.14 | 46/50 | 4/50 | 4 | 0 | 46/50 | 4/50 | 6064 / 2338 | $0.033 |

Total: 50 runs, 57 model calls, 303230 input + 116944 output tokens, $1.65 at API prices.
Models seen: {'claude-sonnet-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout suite
- sarfar: all pass: 40; does not compile: 6; examples pass, hidden test silently wrong: 4
- python: 

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0034 x3, E0040 x1, E0017 x1, E0008 x1, E0006 x1, E0039 x1

## Hidden tests failed in the final attempt
- t23_bank_reconciliation sarfar: reference to an invoice that is not open: left for us even though the amount fits another invoice [wrong] 4/5 runs
