# Rerun after the three language changes (2026-12-14)

The first round is in [RESULTS.md](RESULTS.md). It proposed three changes; the owner approved them and
they were built as SARFAR 0.68 (strings are plain values), 0.69 (a `return` ends its path in the move
checker) and 0.70 (money arithmetic says how it rounds). This file reports the rerun.

## How the rerun was done

- **Ten new tasks** (t21 to t30, suite `holdout`, 148 hidden tests), written by subagents that were told
  not to read the first round's results. Both reference solutions pass every case. A blind solver that
  saw only each ticket and the Python declarations passed every case except one test of t26; that test is
  flagged (see "The flagged test").
- **Three arms on the same tasks**, same model, same harness, 5 repetitions each: Python, SARFAR 0.67 with
  the old language card (`cards/sarfar.md`), and SARFAR 0.70 with the new card (`cards/sarfar-0.70.md`).
  The new card differs from the old one only where the three changes require it.
- The "after" runs used a release-candidate build. Every saved program was replayed on the final
  integrated 0.70 binary afterwards: no result changed.
- Also: the first 20 tasks again on SARFAR 0.70. These tasks are the ones the changes were chosen from,
  so that run shows the fix on known ground, not on new ground.

## 1. New tasks, Sonnet 5.5 (50 runs per column)

| | Python | SARFAR 0.67 | SARFAR 0.70 |
|---|---|---|---|
| All tests passed on the first try | 49/50 | 19/50 | 40/50 |
| All tests passed in the end | 49/50 | 45/50 | 46/50 |
| Runs with a wrong result and no error | 1 | 5 | 4 |
| Model calls per run | 1.00 | 1.62 | 1.14 |
| Tokens per run, in / out | 3,222 / 1,659 | 9,030 / 3,193 | 6,064 / 2,338 |
| Cost per run at API prices | $0.021 | $0.055 | $0.033 |
| First attempts that did not compile | 0 | 27 | 6 |

- Python is still ahead on every line. SARFAR's first-try rate doubled and its extra cost over Python
  fell from 2.6 times to 1.6 times.
- **All ten wrong results (1 Python, 5 old SARFAR, 4 new SARFAR) are the same test of t23**: a payment
  reference names an invoice that is not on the open-items list, and the program has to recognise it as
  an invoice number by its shape. The three changes were not aimed at this. See section 5.
- The six first attempts that still did not compile on 0.70: `for x in xs` on a borrowed list (2), a
  loop item passed where `&T` is wanted (1), `xs.push(v)` (1), a statement after a `return` (1), and the
  model leaving out the required declarations (1). None is about strings, early returns or money.

## 2. New tasks, Haiku 5.5 (50 runs per column; an extra, as in the first round)

| | Python | SARFAR 0.67 | SARFAR 0.70 |
|---|---|---|---|
| All tests passed on the first try | 49/50 | 27/50 | 37/50 |
| All tests passed in the end | 49/50 | 50/50 | 47/50 |
| Runs with a wrong result and no error | 1 | 0 | 3 |
| The same, flagged test left out | 0 | 0 | 0 |
| Model calls per run | 1.00 | 1.54 | 1.20 |

**Here the new SARFAR is worse on correctness, and the cause is the new money functions.** All four
wrong results (1 Python, 3 new SARFAR) are the flagged test of t26. With 0.67, Haiku wrote
`round_to(amount(balance) * rate / 1200d, 2)`: multiply first, then divide, which is exact. With 0.70 it
wrote, in 3 of 5 runs, `monthly := rate / 1200d` and then `mul(balance, monthly, Rounding.HalfUp)`.
Decimal `/` rounds to 18 places, so the exact half cent is lost and 81.005 becomes 81.00. Sonnet used
`prorate(balance, rate, 1200d, Rounding.HalfUp)` in every run, which is exact. So `mul` invites a
pre-computed factor, and decimal division is the one place left where SARFAR still rounds without
saying so.

## 3. The first 20 tasks again, Sonnet 5.5, SARFAR 0.70 (100 runs)

| | Python (first round) | SARFAR 0.67 (first round) | SARFAR 0.70 |
|---|---|---|---|
| All tests passed on the first try | 100/100 | 60/100 | 86/100 |
| ... baseline suite | 15/15 | 8/15 | 15/15 |
| ... main suite | 85/85 | 52/85 | 71/85 |
| All tests passed in the end | 100/100 | 100/100 | 100/100 |
| Runs with a wrong result and no error | 0 | 0 | 0 |
| Model calls | 100 | 146 | 116 |
| Cost at API prices | $1.71 | $3.94 | $2.80 |

A replay of the first round's saved first attempts on a compiler with only changes 1 and 2 (no model
calls, `replay_first.py`) gave 85/100 for Sonnet and 79/100 for Haiku, so nearly all of the gain on
these tasks comes from those two changes.

## 4. Bad data: where SARFAR is now clearly safer

No model calls. Every finished, fully correct program is run again on its first example with one amount
changed (`probe_bad_data.py`). A safe program stops; an unsafe one returns figures.

| Programs that stopped | Python | SARFAR 0.67 | SARFAR 0.70 |
|---|---|---|---|
| Amount with a third decimal, new tasks, Sonnet | 4/49 | 45/45 | 46/46 |
| Amount with a third decimal, new tasks, Haiku | 1/49 | 50/50 | 47/47 |
| One USD amount among EUR, new tasks, Sonnet | cannot tell | 22/35 (63%) | 36/36 (100%) |
| One USD amount among EUR, new tasks, Haiku | cannot tell | 25/40 (63%) | 34/37 (92%) |
| One USD amount among EUR, first 20 tasks, Sonnet | cannot tell | 24/55 (44%) | 48/55 (87%) |

- Python's `Decimal` carries no currency, so a Python program cannot notice a mixed currency at all.
- The programs written for 0.70 do arithmetic on the money value: `amount(` appears 13 times in the 50
  new first attempts against 82 times in the 50 old ones. That is why the currency check now fires.
- Of the 7 programs that still returned figures on the first 20 tasks, 5 are t13, where the changed
  amount is one the correct program never reads, so no program can notice. The other 2 (t14) still
  unwrap with `amount()`. The 3 Haiku misses are all t25.

## 5. The bank-reconciliation test (t23) and the language card

SARFAR has `starts_with`, `strip_prefix` and `is_digit`, but the language card given to the model lists
only a few text functions, while a model knows Python's whole standard library, `re` included. That is
unequal help, and it is a fault of this benchmark. The main comparison keeps the card unchanged, so that
"before" and "after" differ only by the three changes. As a side check, t23 was run 5 more times on
SARFAR 0.70 with a card that also lists the text functions (`cards/sarfar-0.70-text.md`): 4 of 5 runs
passed every test, against 1 of 5 with the plain card. So most of this failure is the card, not the
language.

## 6. The flagged test (t26, loan schedule)

24,301.50 at 4% a year is exactly 81.005 interest for a month, which rounds to 81.01. Code that works
out a monthly rate first (4 / 1200) loses the half cent to the precision of its number type and gets
81.00. The rule is not open; the trap is numerical, and it catches both languages (the blind solver fell
into it in Python). The test stays, and results are also given with it left out.

## 7. What the rerun says

- The three changes did what they were chosen for: compile failures on the first attempt fell from 27
  to 6 of 50 on new tasks, and the mixed-currency check went from 63% to 100% with Sonnet.
- SARFAR is now measurably better than Python at one thing: **stopping on bad money data** (a
  third-decimal amount, a mixed currency). Python returns figures there.
- Python is still better at getting it right the first time and is cheaper.
- New weak points found by the rerun, none of them built:
  1. Decimal division rounds silently, and `mul` invites a pre-computed factor (section 2).
  2. The borrow rules on lists: `for x in xs` on a borrowed list, a loop item where `&T` is wanted.
  3. `xs.push(v)` is not accepted.
  4. The language card should list the text functions (a benchmark fix, not a language change).

## 8. Cost of the rerun

- Model runs: 405 runs, 496 calls, $9.24 at API prices (new tasks before $3.83, after $1.65, Haiku
  $0.70, first 20 tasks on 0.70 $2.80, text-card check $0.26).
- Subagents (Opus 5.5 and Fable 5.2): about 2.3 million tokens: building the three versions 0.95M,
  second-model reviews 0.47M, writing and blind-checking the ten tasks 0.67M, release integration 0.23M.
- The second-model review of 0.69 found a real soundness hole in the first version of the fix (a
  `return` inside the right side of `&&` / `||`); it was fixed before any benchmark run used it.
