| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t21_payroll_net_pay | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2929 / 1028 | $0.014 |
| t21_payroll_net_pay | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4205 / 1277 | $0.018 |
| t22_deferred_revenue | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2896 / 1658 | $0.020 |
| t22_deferred_revenue | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 9148 / 3898 | $0.064 |
| t23_bank_reconciliation | python | 5 | 4/5 | 1.00 | 4/5 | 1/5 | 1 | 0 | 4/5 | 1/5 | 3208 / 1987 | $0.024 |
| t23_bank_reconciliation | sarfar | 5 | 0/5 | 1.20 | 0/5 | 5/5 | 5 | 0 | 0/5 | 5/5 | 5981 / 3656 | $0.048 |
| t24_withholding_tax | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2944 / 980 | $0.014 |
| t24_withholding_tax | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 7033 / 1852 | $0.035 |
| t25_sales_commission | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3378 / 1736 | $0.022 |
| t25_sales_commission | sarfar | 5 | 0/5 | 2.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 10818 / 3210 | $0.062 |
| t26_loan_schedule | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3375 / 1776 | $0.022 |
| t26_loan_schedule | sarfar | 5 | 1/5 | 2.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 10766 / 3308 | $0.063 |
| t27_fx_revaluation | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4318 / 1934 | $0.029 |
| t27_fx_revaluation | sarfar | 5 | 0/5 | 2.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 16999 / 5112 | $0.105 |
| t28_inventory_fifo | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3090 / 2386 | $0.028 |
| t28_inventory_fifo | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5737 / 3350 | $0.044 |
| t29_per_diem | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2885 / 1244 | $0.016 |
| t29_per_diem | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 9033 / 3393 | $0.058 |
| t30_refund_allocation | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3201 / 1865 | $0.023 |
| t30_refund_allocation | sarfar | 5 | 2/5 | 1.80 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 10585 / 2872 | $0.058 |
| ALL holdout | python | 50 | 49/50 | 1.00 | 49/50 | 1/50 | 1 | 0 | 49/50 | 1/50 | 3222 / 1659 | $0.021 |
| ALL holdout | sarfar | 50 | 19/50 | 1.62 | 45/50 | 5/50 | 5 | 0 | 45/50 | 5/50 | 9030 / 3193 | $0.055 |

Total: 100 runs, 131 model calls, 612685 input + 242642 output tokens, $3.83 at API prices.
Models seen: {'claude-sonnet-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout suite
- sarfar: does not compile: 27; all pass: 19; examples pass, hidden test silently wrong: 4
- python: all pass: 49; examples pass, hidden test silently wrong: 1

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0029 x11, E0028 x9, E0006 x5, E0034 x4, E0039 x3, E0032 x2, E0030 x1, E0035 x1

## Hidden tests failed in the final attempt
- t23_bank_reconciliation python: reference to an invoice that is not open: left for us even though the amount fits another invoice [wrong] 1/5 runs
- t23_bank_reconciliation sarfar: reference to an invoice that is not open: left for us even though the amount fits another invoice [wrong] 5/5 runs
