| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t01_invoice_vat | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4685 / 975 | $0.015 |
| t02_allocate | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4343 / 780 | $0.013 |
| t03_approvals | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4456 / 849 | $0.014 |
| t04_cash_application | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6508 / 2407 | $0.036 |
| t05_vat_treatment | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4999 / 1893 | $0.025 |
| t06_split_purchases | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 7397 / 2660 | $0.043 |
| t07_credit_note | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5133 / 1909 | $0.025 |
| t08_marketplace_payout | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5040 / 2180 | $0.027 |
| t09_instalments | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4747 / 2260 | $0.028 |
| t10_fx_settlement | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5070 / 1198 | $0.018 |
| t11_expense_claim | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5096 / 1956 | $0.025 |
| t12_usage_billing | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6293 / 1551 | $0.027 |
| t13_vat_return | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5250 / 1266 | $0.018 |
| t14_late_interest | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8752 / 3073 | $0.052 |
| t15_cost_split | sarfar | 5 | 2/5 | 1.80 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 9845 / 2221 | $0.048 |
| t16_final_invoice | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5186 / 892 | $0.015 |
| t17_three_way_match | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 7900 / 2387 | $0.039 |
| t18_journal_posting | sarfar | 5 | 2/5 | 1.80 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 10162 / 2772 | $0.054 |
| t19_gross_checkout | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5158 / 1643 | $0.022 |
| t20_depreciation | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4813 / 1160 | $0.017 |
| ALL baseline | sarfar | 15 | 15/15 | 1.00 | 15/15 | 0/15 | 0 | 0 | 15/15 | 0/15 | 4494 / 868 | $0.014 |
| ALL main | sarfar | 85 | 71/85 | 1.19 | 85/85 | 0/85 | 0 | 0 | 85/85 | 0/85 | 6315 / 1966 | $0.031 |

Total: 100 runs, 116 model calls, 604211 input + 180199 output tokens, $2.80 at API prices.
Models seen: {'claude-sonnet-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, baseline suite
- sarfar: all pass: 15
- python: 

## First attempt, main suite
- sarfar: all pass: 71; does not compile: 14
- python: 

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0039 x3, E0006 x3, E0034 x3, E0017 x3, E0005 x3, E0040 x1, E0032 x1, E0008 x1, E0029 x1

## Hidden tests failed in the final attempt
