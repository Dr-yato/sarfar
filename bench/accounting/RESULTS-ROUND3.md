# Third round: banking tasks on SARFAR 0.74 (2026-12-16)

Earlier rounds: [RESULTS.md](RESULTS.md) (SARFAR 0.67 against Python) and
[RESULTS-RERUN.md](RESULTS-RERUN.md) (0.67 against 0.70). After the rerun the owner asked to keep going
and make the language strong for bank agents. SARFAR 0.71 to 0.74 followed:

| Version | What it changes | Why (from the rerun) |
|---|---|---|
| 0.71 | Decimal `/` and `*` never round on their own: `div(a, b, places, r)`, `prorate` | A weaker model divided a rate first and got 81.00 for 81.005 |
| 0.72 | `for x in xs` on a borrow, `xs.push(v)`, functions without a result, implicit `&` | All remaining compile failures were of these kinds |
| 0.73 | A `date` type; month-end and day-count rules are named in the call; no clock | Every program hand-rolled day arithmetic |
| 0.74 | `requires` / `ensures` / `invariant`; built-in function names are reserved | A reviewer's one-line rule turns silent wrong money into a stop |

Each version was reviewed by a second model before integration. Those reviews found and removed, among
other things: suggested fixes that compiled when pasted and computed a different amount (0.71), a
day-count convention under the wrong name (0.73), and program code that could switch off a contract by
redeclaring `sum` or `sign` (0.74).

## How this round was done

- **Ten new banking tasks** (t31 to t40, suite `holdout2`, 153 hidden tests): interest accrual,
  overdraft charges, a payment batch with IBAN checks, standing orders, card settlement, FX orders, an
  account statement with card holds, early loan repayment, a term deposit, cash reporting. Written by
  subagents that were told not to read earlier results.
- **Blind check.** A solver that saw only each ticket and the Python declarations passed every case on
  nine tasks. On t37 it failed three tests on a rule that could be read two ways (when a card hold
  lapses); the ticket was reworded with an example date before any run. Expected results did not change.
- **Three arms on the same tasks**, 5 repetitions: Python, SARFAR 0.70, SARFAR 0.74. Dates are
  "YYYY-MM-DD" strings in the declarations, so 0.70 can run the same tasks; contracts are not used in
  the declarations.
- **Language cards.** Both SARFAR cards list the same text functions (the rerun showed the old card
  left them out, which was unfair to SARFAR against Python's standard library). `cards/sarfar-0.74.md`
  adds only what 0.71 to 0.74 changed; every claim in it was run on the 0.74 binary.

## 1. New banking tasks, Sonnet 5.5 (50 runs per column)

| | Python | SARFAR 0.70 | SARFAR 0.74 |
|---|---|---|---|
| All tests passed on the first try | 50/50 | 40/50 | 48/50 |
| All tests passed in the end | 50/50 | 50/50 | 50/50 |
| Runs with a wrong result and no error | 0 | 0 | 0 |
| Model calls per run | 1.00 | 1.20 | 1.04 |
| Tokens per run, in / out | 3,283 / 1,760 | 7,226 / 2,740 | 6,970 / 2,063 |
| Cost per run at API prices | $0.022 | $0.041 | $0.029 |

- The two first attempts that did not compile on 0.74: the model left out the required declarations
  (1), and `slice(...) + slice(...)` (arrays do not join with `+`) (1).
- SARFAR 0.74 costs 1.3 times what Python costs per run. At the start (0.67) it was 2.6 times. The
  rest of the gap is the longer language card (input tokens), not extra attempts.

## 2. New banking tasks, Haiku 5.5 (50 runs per column; an extra, as before)

| | Python | SARFAR 0.70 | SARFAR 0.74 |
|---|---|---|---|
| All tests passed on the first try | 50/50 | 37/50 | 38/50 |
| All tests passed in the end | 50/50 | 49/50 | 48/50 |
| Runs with a wrong result and no error | 0 | 1 | 2 |
| Model calls per run | 1.00 | 1.26 | 1.22 |

**With the weaker model, 0.74 is not better than 0.70 on these tasks, and Python is clearly ahead.**
- Nine of the ten first attempts that did not compile on 0.74 are the same thing: Haiku left out the
  struct declarations the task gives ("undefined name `Report`"). It does not do that in Python. This
  is about following the instruction, not about a language rule, and one more call fixes it.
- The two wrong results are both t39 (term deposit), both slips in the logic: one program applied the
  "fewer than 30 calendar days" rule to the day count of the convention instead of calendar days; the
  other got one actual-days case wrong. A contract in the declaration could not have caught them
  without a reviewer writing that rule. On 0.70 the one wrong result was t40 (a window boundary).

## 3. The earlier tasks on 0.74

| First attempts passing every test | SARFAR 0.67 | SARFAR 0.70 | SARFAR 0.74 | Python |
|---|---|---|---|---|
| First 20 tasks, Sonnet (100 runs) | 60 | 86 | 96 | 100 |
| Second 10 tasks, Sonnet (50 runs) | 19 | 40 | 47 | 49 |
| Second 10 tasks, Haiku (50 runs) | 27 | 37 | 41 | 49 |

- These tasks are the ones the changes were chosen from, so this is known ground.
- **The loan-interest trap is gone.** On 0.70, Haiku returned a wrong result in 3 of 50 runs on the
  second set (the flagged t26 test: a monthly rate divided out first). On 0.74 it is 0 of 50: that
  code no longer compiles, and the compiler's fix is the exact `prorate` call.
- Sonnet on 0.74: 149 of 150 runs passed everything in the end; the one wrong result is the t23
  bank-reconciliation test (1 of 5 runs; it was 4 of 5 before the card listed the text functions).
- No first attempt hand-rolls a day number any more (18 did on 0.70).

Across all 40 tasks with Sonnet: SARFAR 0.74 passed every test on the first try in 191 of 200 runs,
Python in 199 of 200.

## 4. Bad data

Every finished, fully correct program, run again on its first example with one amount changed
(`probe_bad_data.py`, no model calls). A safe program stops.

| Programs that stopped | Python | SARFAR 0.70 | SARFAR 0.74 |
|---|---|---|---|
| Third-decimal amount, banking tasks, Sonnet | 0/50 | 50/50 | 50/50 |
| One USD amount among EUR, banking tasks, Sonnet | cannot tell | 45/45 | 45/45 |
| Third-decimal amount, 30 earlier tasks, Sonnet | (15/100 and 4/49 before) | | 149/149 |
| One USD amount among EUR, 30 earlier tasks, Sonnet | cannot tell | | 88/94 |

Of the 6 misses on the earlier tasks, 5 are t13, where the changed amount is one the correct program
never reads.

## 5. What this round says

- On tasks nobody tuned for, with a strong model, SARFAR 0.74 is close to Python on first-try success
  (48 against 50 of 50) and equal on final correctness, at 1.3 times the cost.
- SARFAR's measured advantage is unchanged and large: **bad money data stops the program** (50 of 50
  against 0 of 50), and a mixed currency is caught at all.
- With a weak model Python is still clearly better on first-try success. The main cause now is not a
  language rule but declarations left out of the file.
- Wrong results that ran without an error are now rare in every arm and are logic slips. The language
  cannot remove those; a reviewer's contract can, when one is written. Contracts were not part of
  this round's declarations, so their effect is not measured here (the 0.74 commit shows five broken
  benchmark programs that stop once the one-line rule is added).

## 6. Candidates found by this round (not built)

1. Arrays that join with `+` (one compile failure).
2. A clearer first error when the given declarations are missing, or a prompt that says the test
   program does not supply them (a benchmark change, to make equally for both languages).
3. Contracts in the benchmark's declarations, with a Python arm that gets the same rules as `assert`
   lines, to measure what contracts add.

## 7. Cost

- Model runs of this round: 500 runs, 552 calls, $10.04 at API prices (banking tasks, Sonnet: $4.57;
  the 30 earlier tasks on 0.74, Sonnet: $4.50; Haiku: $0.97).
- Subagents for 0.71 to 0.74, their reviews, integration, the ten tasks and their checks: roughly 4.4
  million tokens (Opus 5.5 and Fable 5.2, one Sonnet 5.5 agent for the reference migration). The
  5-hour usage limit stopped the agents four times; each time they were resumed with their work intact.
