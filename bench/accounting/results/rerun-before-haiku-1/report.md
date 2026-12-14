| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t21_payroll_net_pay | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2950 / 2188 | $0.001 |
| t21_payroll_net_pay | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4228 / 4413 | $0.002 |
| t22_deferred_revenue | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2917 / 4561 | $0.002 |
| t22_deferred_revenue | sarfar | 5 | 1/5 | 2.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 13139 / 14476 | $0.009 |
| t23_bank_reconciliation | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3230 / 5530 | $0.003 |
| t23_bank_reconciliation | sarfar | 5 | 1/5 | 2.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 12348 / 21711 | $0.013 |
| t24_withholding_tax | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2966 / 2442 | $0.001 |
| t24_withholding_tax | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5339 / 6502 | $0.004 |
| t25_sales_commission | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3400 / 3804 | $0.002 |
| t25_sales_commission | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5945 / 9142 | $0.005 |
| t26_loan_schedule | python | 5 | 4/5 | 1.00 | 4/5 | 1/5 | 1 | 0 | 5/5 | 0/5 | 3397 / 4911 | $0.003 |
| t26_loan_schedule | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4672 / 7811 | $0.004 |
| t27_fx_revaluation | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3610 / 4926 | $0.003 |
| t27_fx_revaluation | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 9702 / 12462 | $0.007 |
| t28_inventory_fifo | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3112 / 7205 | $0.004 |
| t28_inventory_fifo | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5794 / 11441 | $0.006 |
| t29_per_diem | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2906 / 3423 | $0.002 |
| t29_per_diem | sarfar | 5 | 0/5 | 2.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 12544 / 9731 | $0.007 |
| t30_refund_allocation | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3223 / 4870 | $0.003 |
| t30_refund_allocation | sarfar | 5 | 1/5 | 2.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 12532 / 13623 | $0.009 |
| ALL holdout | python | 50 | 49/50 | 1.00 | 49/50 | 1/50 | 1 | 0 | 50/50 | 0/50 | 3171 / 4386 | $0.002 |
| ALL holdout | sarfar | 50 | 27/50 | 1.54 | 50/50 | 0/50 | 0 | 0 | 50/50 | 0/50 | 8624 / 11131 | $0.007 |

Total: 100 runs, 127 model calls, 589800 input + 775900 output tokens, $0.45 at API prices.
Models seen: {'claude-haiku-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, holdout suite
- sarfar: all pass: 27; does not compile: 23
- python: all pass: 49; examples pass, hidden test silently wrong: 1

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0029 x11, E0006 x6, E0028 x5, E0039 x3, E0030 x2, E0035 x2, E0034 x1

## Hidden tests failed in the final attempt
- t26_loan_schedule python: 24,301.50 x 4% / 12 is exactly 81.005, so 81.01; a monthly rate worked out first (0.3333...%) gives 81.00; boundary on commercial rounding ⚑ [wrong] 1/5 runs
