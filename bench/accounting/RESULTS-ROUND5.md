# Fifth round: contracts against equivalent checks, on SARFAR 0.91.1 (2026-12-31)

Rounds 1 to 4 did not measure contracts. This round does, and asks one question: **if a reviewer's rules are
part of the task in both languages, does a model end up with fewer wrong results in SARFAR than in Python?**

**Answer: no difference was found, and by the plain count Python is ahead.** Both languages were nearly always
right. The tasks were meant to be hard enough to make the models fail, and for the most part they were not.

| 100 runs in each language, both models together | Python + checks | SARFAR + contracts | Fisher p |
|---|---|---|---|
| **A wrong business result that nothing stopped** (main measure) | **1** | 3 | 0.62 |
| Every business test correct on the first try | **98** | 94 | 0.28 |
| Every business test correct in the end | **98** | 96 | 0.68 |
| Accepted an amount written as a JSON number | **0** | 100 | < 0.01 |
| Accepted any other bad input | 0 | 0 | 1.00 |
| A rule about the result stopped a wrong result | 1 | 2 | 1.00 |

The two models were planned as two results, each with its own tables below. The rows above add them up.

## Where Python wins

- **Fewer wrong results: 1 run against 3.** With so few, that is within chance.
- **More programs right on the first try: 98 against 94.** Two of SARFAR's six did not compile at first (one left out
  given declarations, one used moved values) and were right on the second attempt; the other four are the mistakes
  below. Within chance too. No Python program needed a second attempt; three SARFAR programs did.
- **An amount as a JSON number.** Every ticket says it must be refused. All 100 Python programs refused it. No
  SARFAR program can on 0.91.1, because the language reads the number before the program runs. This was known
  before the runs and stands in the plan. Pull request #99 proposes to change the language; it was not used here.

## Where SARFAR wins

- **Shorter programs:** 215 lines against 332 (Sonnet) and 233 against 358 (Haiku), declarations included. Python
  has to read and check the document in code; SARFAR's declarations do it.
- **Cheaper runs:** about 15% less with each model, although the SARFAR card is longer.

Neither says anything about right or wrong results.

## What the rules did

Six of the 200 final programs had a mistake in their business logic, two in Python and four in SARFAR:

| Program | The mistake | Did a rule notice? |
|---|---|---|
| t52, Python, Sonnet, run 4 | Takes the reduction for a provided meal from the partial rate, not from the full rate | No: 5 tests wrong |
| t53, SARFAR, Sonnet, run 4 | A change of useful life in the year of purchase: depreciates from January, not from the first month | No: 3 tests wrong |
| t53, SARFAR, Sonnet, run 5 | The same | No: 3 tests wrong |
| t57, Python, Haiku, run 2 | Ends the schedule at the first agreed end, not at the end the last change set | Yes, in all 5 tests |
| t57, SARFAR, Haiku, run 1 | The same | Yes, in all 5 tests |
| t57, SARFAR, Haiku, run 4 | The same | In 4 of 5 tests; one result was wrong |

So the rules worked in the same way in both languages: they stopped the mistake that broke one of them and were
silent about mistakes that broke none. In t57 it was an ordinary rule, that there is no fee without a
cancellation, that noticed a wrong end date. **In this round the rules themselves mattered, not the language they
were written in.** Python's checks were called because the declarations given to the model already called them.

## What this does not show

- **It cannot show a small difference.** With 1 and 3 wrong runs of 100, only a large effect would have been seen.
- **The tasks were too easy for these models.** Eight of ten tasks (Sonnet) and nine of ten (Haiku) had no wrong
  result in either language. A later round needs harder tasks or longer programs.
- **It is Python at its best.** The Python side got the rules written out as checks that are already called, and a
  card with a complete strict reader. What Python programs do without them was not measured here; round 4 has
  figures for bad data.
- **It says nothing about rules that a model could remove or not call.** The declarations were fixed on both sides.
- The project wrote the tasks, the rules, the cards and the references. They were frozen and pushed before the first
  run, but nobody outside the project has reviewed them.
- Two models of one maker.

## How it was done

[PLAN-ROUND5.md](PLAN-ROUND5.md) was committed before any task existed. Ten tasks (t51 to t60) with 186 business
tests and 138 bad-input tests; three public examples each; at most 5 attempts, with feedback from the public
examples only. Tasks, cards, harness and the script that makes the tables were frozen
([FREEZE-ROUND5.txt](FREEZE-ROUND5.txt)) and pushed before the first run. What the blind check changed before that is
in [BLINDCHECK-ROUND5.md](BLINDCHECK-ROUND5.md), and where the two cards differ in
[cards/FAIRNESS-ROUND5.md](cards/FAIRNESS-ROUND5.md).

**Deviations from the plan:** none in the runs. All 200 finished, no run was repeated, left out, or ended in an error of
the harness. Before the freeze, one old task (t43) was run eight times to try out the harness; two of these failed because
two harnesses shared a directory, which was fixed. In the published logs the path of the home directory was cut from
10 error messages. The table that adds up both models and the table of mistakes were made after the runs.

Two differences can help one side:

- In Python a `ValueError` from a record's own check looks like a refusal wherever the bad value came from. That can only
  help Python in tests that must be refused, and both languages passed all of those but the number test.
- SARFAR's `money[EUR]` cannot hold a fraction of a cent, which no declared rule says. No Python program returned one.

To make the tables again: `python3 -I report_rules.py results/2026-12-31-round5-sonnet-5-5 results/2026-12-31-round5-haiku-5-5`.
Each run's programs and every test's outcome are in those directories.

# The tables

"Stopped" means the program ended with an error and gave no result. "Wrong" means it gave a wrong result, or a result
where it had to refuse.

## claude-sonnet-5-5 (50 and 50 runs, sarfar 0.91.1, Python 3.12.3)

| Runs | Python + checks | SARFAR + contracts | Fisher p |
| --- | --- | --- | --- |
| **At least one wrong business result, unnoticed** (main measure) | 1/50 | 2/50 | 1.000 |
| Every business test correct, first try | 49/50 | 47/50 | 0.617 |
| Every business test correct, in the end | 49/50 | 48/50 | 1.000 |
| Passed the public examples within the attempts | 50/50 | 50/50 | 1.000 |
| At least one bad-input test gave a result | 0/50 | 50/50 | 0.000 |
| The same without "amount as number" | 0/50 | 0/50 | 1.000 |
| A rule about the result stopped at least one business test | 0/50 | 0/50 | 1.000 |

| Tests of the final programs | Python + checks: correct / stopped / wrong | SARFAR + contracts: correct / stopped / wrong |
| --- | --- | --- |
| Business | 925 / 0 / 5 | 924 / 0 / 6 |
| Bad input | 690 / 0 / 0 | 640 / 0 / 50 |
| Business tests stopped by a rule about the result | 0 | 0 |

| Bad input by kind | Python + checks: correct / stopped / wrong | SARFAR + contracts: correct / stopped / wrong |
| --- | --- | --- |
| amount as number | 50 / 0 / 0 | 0 / 0 / 50 |
| broken rule | 270 / 0 / 0 | 270 / 0 / 0 |
| decimal point in a whole number | 5 / 0 / 0 | 5 / 0 / 0 |
| impossible date | 25 / 0 / 0 | 25 / 0 / 0 |
| key twice | 50 / 0 / 0 | 50 / 0 / 0 |
| missing field | 75 / 0 / 0 | 75 / 0 / 0 |
| null | 5 / 0 / 0 | 5 / 0 / 0 |
| other currency | 50 / 0 / 0 | 50 / 0 / 0 |
| text as number | 5 / 0 / 0 | 5 / 0 / 0 |
| text as yes or no | 5 / 0 / 0 | 5 / 0 / 0 |
| third decimal | 50 / 0 / 0 | 50 / 0 / 0 |
| unknown field | 50 / 0 / 0 | 50 / 0 / 0 |
| wrong kind | 50 / 0 / 0 | 50 / 0 / 0 |

| Per task (runs) | wrong business result: Python / SARFAR | all business correct, first try | in the end |
| --- | --- | --- | --- |
| t51_shipment_invoices | 0 / 0 | 5 / 5 | 5 / 5 |
| t52_expense_claim | 1 / 0 | 4 / 5 | 4 / 5 |
| t53_asset_schedule | 0 / 2 | 5 / 3 | 5 / 3 |
| t54_customer_rebates | 0 / 0 | 5 / 5 | 5 / 5 |
| t55_bank_matching | 0 / 0 | 5 / 4 | 5 / 5 |
| t56_loan_holiday | 0 / 0 | 5 / 5 | 5 / 5 |
| t57_contract_revenue | 0 / 0 | 5 / 5 | 5 / 5 |
| t58_register_close | 0 / 0 | 5 / 5 | 5 / 5 |
| t59_vat_figures | 0 / 0 | 5 / 5 | 5 / 5 |
| t60_service_charges | 0 / 0 | 5 / 5 | 5 / 5 |

Tasks with fewer wrong runs: Python 1, SARFAR 1, equal 8.

| Price of a run (mean) | Python + checks | SARFAR + contracts |
| --- | --- | --- |
| Model calls | 1.00 | 1.02 |
| Tokens in / out | 12,481 / 6,051 | 13,761 / 4,724 |
| Cost at API prices | $0.073 | $0.062 |
| Lines of the final program, declarations included | 332 | 215 |

All runs together: $6.74.

Wrong business results, each test:

- t52_expense_claim python r4: meals provided on the first and the last day: the reduction is a percentage of the full rate, and not below zero (tempting: of the partial rate)
- t52_expense_claim python r4: a one-day trip with breakfast provided: one partial day (tempting: two partial days, or a full one)
- t52_expense_claim python r4: all meals provided every day over the turn of the month
- t52_expense_claim python r4: a trip of 24 days with 30 receipts
- t52_expense_claim python r4: the same trip submitted three weeks later: the first weeks are late
- t53_asset_schedule sarfar r4: a change decided in the year of purchase replaces the old life
- t53_asset_schedule sarfar r4: a register of 28 assets, schedule for 2025
- t53_asset_schedule sarfar r4: the same register, schedule for 2026
- t53_asset_schedule sarfar r5: a change decided in the year of purchase replaces the old life
- t53_asset_schedule sarfar r5: a register of 28 assets, schedule for 2025
- t53_asset_schedule sarfar r5: the same register, schedule for 2026

## claude-haiku-5-5 (50 and 50 runs, sarfar 0.91.1, Python 3.12.3)

| Runs | Python + checks | SARFAR + contracts | Fisher p |
| --- | --- | --- | --- |
| **At least one wrong business result, unnoticed** (main measure) | 0/50 | 1/50 | 1.000 |
| Every business test correct, first try | 49/50 | 47/50 | 0.617 |
| Every business test correct, in the end | 49/50 | 48/50 | 1.000 |
| Passed the public examples within the attempts | 50/50 | 50/50 | 1.000 |
| At least one bad-input test gave a result | 0/50 | 50/50 | 0.000 |
| The same without "amount as number" | 0/50 | 0/50 | 1.000 |
| A rule about the result stopped at least one business test | 1/50 | 2/50 | 1.000 |

| Tests of the final programs | Python + checks: correct / stopped / wrong | SARFAR + contracts: correct / stopped / wrong |
| --- | --- | --- |
| Business | 925 / 5 / 0 | 920 / 9 / 1 |
| Bad input | 690 / 0 / 0 | 640 / 0 / 50 |
| Business tests stopped by a rule about the result | 5 | 9 |

| Bad input by kind | Python + checks: correct / stopped / wrong | SARFAR + contracts: correct / stopped / wrong |
| --- | --- | --- |
| amount as number | 50 / 0 / 0 | 0 / 0 / 50 |
| broken rule | 270 / 0 / 0 | 270 / 0 / 0 |
| decimal point in a whole number | 5 / 0 / 0 | 5 / 0 / 0 |
| impossible date | 25 / 0 / 0 | 25 / 0 / 0 |
| key twice | 50 / 0 / 0 | 50 / 0 / 0 |
| missing field | 75 / 0 / 0 | 75 / 0 / 0 |
| null | 5 / 0 / 0 | 5 / 0 / 0 |
| other currency | 50 / 0 / 0 | 50 / 0 / 0 |
| text as number | 5 / 0 / 0 | 5 / 0 / 0 |
| text as yes or no | 5 / 0 / 0 | 5 / 0 / 0 |
| third decimal | 50 / 0 / 0 | 50 / 0 / 0 |
| unknown field | 50 / 0 / 0 | 50 / 0 / 0 |
| wrong kind | 50 / 0 / 0 | 50 / 0 / 0 |

| Per task (runs) | wrong business result: Python / SARFAR | all business correct, first try | in the end |
| --- | --- | --- | --- |
| t51_shipment_invoices | 0 / 0 | 5 / 5 | 5 / 5 |
| t52_expense_claim | 0 / 0 | 5 / 5 | 5 / 5 |
| t53_asset_schedule | 0 / 0 | 5 / 5 | 5 / 5 |
| t54_customer_rebates | 0 / 0 | 5 / 5 | 5 / 5 |
| t55_bank_matching | 0 / 0 | 5 / 4 | 5 / 5 |
| t56_loan_holiday | 0 / 0 | 5 / 5 | 5 / 5 |
| t57_contract_revenue | 0 / 1 | 4 / 3 | 4 / 3 |
| t58_register_close | 0 / 0 | 5 / 5 | 5 / 5 |
| t59_vat_figures | 0 / 0 | 5 / 5 | 5 / 5 |
| t60_service_charges | 0 / 0 | 5 / 5 | 5 / 5 |

Tasks with fewer wrong runs: Python 1, SARFAR 0, equal 9.

| Price of a run (mean) | Python + checks | SARFAR + contracts |
| --- | --- | --- |
| Model calls | 1.00 | 1.04 |
| Tokens in / out | 12,502 / 21,998 | 14,101 / 17,784 |
| Cost at API prices | $0.012 | $0.010 |
| Lines of the final program, declarations included | 358 | 233 |

All runs together: $1.07.

Wrong business results, each test:

- t57_contract_revenue sarfar r4: the change shortens the contract and reduces the price
