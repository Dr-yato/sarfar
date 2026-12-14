| task | lang | runs | first-try pass | avg calls | final: all hidden pass | silent wrong runs | wrong hidden cases | crashed hidden cases | all pass, flagged tests left out | silent wrong, flagged left out | tokens in/out per run | cost per run |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| t01_invoice_vat | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2751 / 1649 | $0.001 |
| t01_invoice_vat | sarfar | 5 | 1/5 | 2.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 11839 / 6221 | $0.005 |
| t02_allocate | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2415 / 1663 | $0.001 |
| t02_allocate | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4747 / 4412 | $0.003 |
| t03_approvals | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2519 / 1011 | $0.001 |
| t03_approvals | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3830 / 2234 | $0.001 |
| t04_cash_application | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2875 / 4248 | $0.002 |
| t04_cash_application | sarfar | 5 | 1/5 | 2.20 | 4/5 | 1/5 | 1 | 0 | 4/5 | 1/5 | 12914 / 12934 | $0.008 |
| t05_vat_treatment | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3101 / 5392 | $0.003 |
| t05_vat_treatment | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6926 / 9485 | $0.006 |
| t06_split_purchases | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2667 / 3004 | $0.002 |
| t06_split_purchases | sarfar | 5 | 3/5 | 1.40 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6420 / 7627 | $0.005 |
| t07_credit_note | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3227 / 5785 | $0.003 |
| t07_credit_note | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5955 / 12196 | $0.007 |
| t08_marketplace_payout | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3145 / 7921 | $0.004 |
| t08_marketplace_payout | sarfar | 5 | 1/5 | 2.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 14154 / 16079 | $0.010 |
| t09_instalments | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2825 / 5058 | $0.003 |
| t09_instalments | sarfar | 5 | 2/5 | 1.60 | 4/5 | 1/5 | 4 | 0 | 4/5 | 1/5 | 8836 / 12191 | $0.007 |
| t10_fx_settlement | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3191 / 3658 | $0.002 |
| t10_fx_settlement | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4444 / 5800 | $0.003 |
| t11_expense_claim | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3188 / 4919 | $0.003 |
| t11_expense_claim | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4471 / 11905 | $0.006 |
| t12_usage_billing | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3005 / 3191 | $0.002 |
| t12_usage_billing | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 5540 / 5514 | $0.003 |
| t13_vat_return | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3345 / 2878 | $0.002 |
| t13_vat_return | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4625 / 4315 | $0.002 |
| t14_late_interest | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3028 / 4251 | $0.002 |
| t14_late_interest | sarfar | 5 | 3/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8389 / 10442 | $0.006 |
| t15_cost_split | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2950 / 2854 | $0.002 |
| t15_cost_split | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8450 / 6866 | $0.005 |
| t16_final_invoice | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3289 / 1940 | $0.001 |
| t16_final_invoice | sarfar | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 4561 / 3109 | $0.002 |
| t17_three_way_match | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3500 / 4099 | $0.002 |
| t17_three_way_match | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6112 / 8836 | $0.005 |
| t18_journal_posting | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2958 / 3226 | $0.002 |
| t18_journal_posting | sarfar | 5 | 2/5 | 1.60 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 8163 / 8859 | $0.005 |
| t19_gross_checkout | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 3264 / 5526 | $0.003 |
| t19_gross_checkout | sarfar | 5 | 4/5 | 1.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 6272 / 8963 | $0.005 |
| t20_depreciation | python | 5 | 5/5 | 1.00 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 2902 / 4131 | $0.002 |
| t20_depreciation | sarfar | 5 | 0/5 | 2.20 | 5/5 | 0/5 | 0 | 0 | 5/5 | 0/5 | 11800 / 9135 | $0.006 |
| ALL baseline | python | 15 | 15/15 | 1.00 | 15/15 | 0/15 | 0 | 0 | 15/15 | 0/15 | 2562 / 1441 | $0.001 |
| ALL baseline | sarfar | 15 | 10/15 | 1.47 | 15/15 | 0/15 | 0 | 0 | 15/15 | 0/15 | 6805 / 4289 | $0.003 |
| ALL main | python | 85 | 85/85 | 1.00 | 85/85 | 0/85 | 0 | 0 | 85/85 | 0/85 | 3086 / 4240 | $0.002 |
| ALL main | sarfar | 85 | 53/85 | 1.45 | 83/85 | 2/85 | 5 | 0 | 83/85 | 2/85 | 7531 / 9074 | $0.005 |

Total: 200 runs, 245 model calls, 1043038 input + 1217723 output tokens, $0.72 at API prices.
Models seen: {'claude-haiku-5-5'} | files written by the model: none
Runs that never passed the examples: none

## First attempt, baseline suite
- sarfar: all pass: 10; does not compile: 5
- python: all pass: 15

## First attempt, main suite
- sarfar: all pass: 53; does not compile: 32
- python: all pass: 85

## SARFAR compiler diagnostics seen (number of attempts that hit each id)
E0028 x20, E0029 x12, E0039 x6, E0006 x6, E0008 x3, E0030 x3, E0005 x2, E0035 x2, E0034 x1, E0017 x1

## Hidden tests failed in the final attempt
- t04_cash_application sarfar: discount 2% of 100.25 = 2.005 rounds to 2.01 (half-even gives 2.00 and a part payment) [wrong] 1/5 runs
- t09_instalments sarfar: 60 instalments over five years, through the leap February of 2028; the 0.40 left over goes on the first (spreading gives forty of 166.67) [wrong] 1/5 runs
- t09_instalments sarfar: 75.02 in 3: 25.02, 25.00, 25.00 is allowed [wrong] 1/5 runs
- t09_instalments sarfar: down payment half cent rounds up: 15% of 1000.30 = 150.045 -> 150.05; the 850.25 left splits 121.49 + 6 x 121.46 [wrong] 1/5 runs
- t09_instalments sarfar: two left-over cents both go on the first instalment: 66.68, 66.66, 66.66 (spreading gives 66.67, 66.67, 66.66) [wrong] 1/5 runs
