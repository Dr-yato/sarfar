| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t21_payroll_net_pay | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4873 / 3695 | $0.002 |
| t22_deferred_revenue | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6129 / 8980 | $0.005 |
| t23_bank_reconciliation | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 7119 / 15856 | $0.009 |
| t24_withholding_tax | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6162 / 5210 | $0.003 |
| t25_sales_commission | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6724 / 7440 | $0.004 |
| t26_loan_schedule | sarfar | 5 | 2/5 | 1.00 | 2/5 | 3/5 | 3 | 0 | 5/5 | 0/5 | 5319 / 7337 | $0.004 |
| t27_fx_revaluation | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 7203 / 10856 | $0.006 |
| t28_inventory_fifo | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8726 / 10377 | $0.006 |
| t29_per_diem | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6123 / 8423 | $0.005 |
| t30_refund_allocation | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8955 / 10250 | $0.006 |
| ALL holdout | sarfar | 50 | 37/50 | 1.20 | 47/50 | 3/50 | 3 | 0 | 50/50 | 0/50 | 6733 / 8842 | $0.005 |

Total: 50 runs, 60 model calls, 336688 input + 442136 output tokens, $0.25 at API prices.
Models seen: {'claude-haiku-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout suite
- sarfar: all pass: 37; does not compile: 9; examples pass, hidden test silently wrong: 3; wrong result on an example: 1
- python: 

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0006 x5, E0039 x2, E0035 x1, E0017 x1, E0030 x1, E0033 x1

## Hidden tests failed in the final attempt
- t26_loan_schedule sarfar: 24,301.50 x 4% / 12 is exactly 81.005, so 81.01; a monthly rate worked out first (0.3333...%) gives 81.00; boundary on commercial rounding ⚑ [wrong] 3/5 runs
