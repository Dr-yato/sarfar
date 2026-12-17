| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t21_payroll_net_pay | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6267 / 3369 | $0.002 |
| t22_deferred_revenue | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6243 / 6547 | $0.004 |
| t23_bank_reconciliation | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 11772 / 16181 | $0.010 |
| t24_withholding_tax | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 9819 / 5473 | $0.004 |
| t25_sales_commission | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8695 / 7078 | $0.004 |
| t26_loan_schedule | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6711 / 7176 | $0.004 |
| t27_fx_revaluation | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6911 / 7772 | $0.004 |
| t28_inventory_fifo | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8594 / 9267 | $0.005 |
| t29_per_diem | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6227 / 5519 | $0.003 |
| t30_refund_allocation | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 12689 / 9503 | $0.006 |
| ALL holdout | sarfar | 50 | 41/50 | 1.18 | 50/50 | 0/50 | 0 | 0 | 50/50 | 0/50 | 8393 / 7789 | $0.005 |

Total: 50 runs, 59 model calls, 419658 input + 389454 output tokens, $0.24 at API prices.
Models seen: {'claude-haiku-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout suite
- sarfar: all pass: 41; does not compile: 9
- python: 

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0006 x6, E0039 x4, E0005 x1, E0030 x1, E0033 x1

## Hidden tests failed in the final attempt
