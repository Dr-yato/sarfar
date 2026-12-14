# Results: SARFAR vs Python on 20 accounting tasks (2026-12-14)

SARFAR 0.67.0 against Python 3.12 with `decimal`. Each task was solved 5 times in each language by the
same model, with no tools, from a language card, the ticket, the required declarations and two examples.
The model got feedback from the two examples only, for at most 5 attempts. 310 hidden tests in total.

- Main run: `claude-sonnet-5-5`, in `results/main-1`.
- Second run with a weaker model: `claude-haiku-5-5`, in `results/haiku-1`. It was added because the
  main run showed no money mistakes in either language.

Every one of the 17 real-ticket tasks was also solved from the ticket alone by a model that had not seen
the answers (Fable 5.2 or Opus 5.5, never the model that wrote the task). It passed every hidden test, so
the expected results can be worked out from the tickets.

## 1. Headline

| | Sonnet 5.5, Python | Sonnet 5.5, SARFAR | Haiku 5.5, Python | Haiku 5.5, SARFAR |
|---|---|---|---|---|
| Runs | 100 | 100 | 100 | 100 |
| All tests passed on the first try | 100 | 60 | 100 | 63 |
| All tests passed in the end | 100 | 100 | 100 | 98 |
| Runs with wrong money and no error | 0 | 0 | 0 | 2 |
| Model calls | 100 | 146 | 100 | 145 |
| Tokens in + out | 298k + 133k | 718k + 228k | 301k + 382k | 742k + 836k |
| Cost at API prices | $1.71 | $3.94 | $0.21 | $0.51 |

Python wins on every measure. Both models wrote correct money logic in Python every time, on the first
try. In SARFAR they wrote the same correct logic, but about 4 in 10 first attempts did not compile, which
more than doubles the cost. The two wrong results that ran without an error are both in SARFAR.

No test that hinges on a rule that could go either way failed in any run, so the figures are the same
with and without those tests. The baseline tasks (t01 to t03, rules spelled out) and the real-ticket
tasks (t04 to t20) show the same picture; `report.md` in each results directory has both.

## 2. Why SARFAR first attempts failed

All 77 failed first attempts are compile errors. None is a money mistake. Each was read and put under
its main cause.

| Cause | Sonnet | Haiku | Total |
|---|---|---|---|
| A string is treated as moved: it was passed to a function and used again, or read out of a list or a struct that is only borrowed (`parts[0]`, `inv.date`) | 15 | 11 | 26 |
| Compiler bug: after `if ... { return x }`, `x` is reported as moved for the rest of the function | 10 | 8 | 18 |
| Borrow rules on lists, maps and structs: `for x in xs` on a borrowed list, a loop item passed to a `&T` parameter, a struct read out of a list, a list passed to two functions, `m.insert(k, m.get(k) + v)` | 5 | 9 | 14 |
| The model left out the required struct declarations | 1 | 6 | 7 |
| `xs.push(v)` instead of `push(&mut xs, v)` | 5 | 0 | 5 |
| A helper function with no return value (SARFAR requires `-> type`) | 3 | 1 | 4 |
| Other (missing `mut`, `=` for `:=`, unreachable statement) | 1 | 2 | 3 |
| Total | 40 | 37 | 77 |

58 of the 77 (75%) come from the ownership rules. These rules protect memory. They did not prevent a
single money mistake in 200 SARFAR runs.

11 of Sonnet's 15 string failures are in hand-written date parsing. SARFAR has no date type, so every
task with dates needs about 20 lines of calendar arithmetic that Python gets from `datetime`.

## 3. The two wrong results that ran without an error (both Haiku, both SARFAR)

- t09 instalments: the program used the built-in `split`, which spreads left-over cents one per part.
  The ticket puts all left-over cents on the first instalment. In Python there is no such built-in, and
  all 5 runs wrote the rule from the ticket by hand, correctly.
- t04 cash application: the program rounded the amount after discount instead of the discount. This is
  a slip in the logic and cannot be blamed on a SARFAR feature.

The people writing the reference solutions hit a related trap six times: `money * decimal` and `convert`
round half to even without saying so. The short natural form (`net * 0.19d`,
`convert(m, "EUR", rate)`) compiles, passes both examples, and fails only hidden tests that need
commercial rounding. The models avoided it in these runs because the language card warns about it.

## 4. Where SARFAR is already safer: bad data

A probe with no model calls (`probe_bad_data.py`): every finished, fully correct program was run again
on its first example with one amount changed to something that should never be accepted.

| Bad input | Python programs that stopped | SARFAR programs that stopped |
|---|---|---|
| An amount with a third decimal (12.905 EUR), Sonnet's programs | 15 of 100 | 100 of 100 |
| The same, Haiku's programs | 13 of 100 | 98 of 98 |
| One amount in USD among EUR amounts, single-currency tickets, Sonnet's programs | cannot tell them apart | 24 of 55 |
| The same, Haiku's programs | cannot tell them apart | 16 of 54 |

- Third decimal: a SARFAR `money` value cannot hold half a cent, so the bad amount is stopped where the
  data enters. This holds by construction, whatever the model writes. 85 of 100 Python programs returned
  figures, for example a net of 7000.005.
- Wrong currency: a Python `Decimal` carries no currency, so no Python program can notice. SARFAR
  programs notice only 44% (Sonnet) and 30% (Haiku) of the time. The others take the number out with
  `amount(m)`, calculate in decimals, and wrap the result again as `money(..., "EUR")`, which throws the
  check away. They do this because money arithmetic with commercial rounding has no direct form.

This probe is not part of the benchmark score: the tickets do not ask for these checks.

## 5. What this means

- For writing money logic from a clear ticket, current models are already correct in Python with
  `decimal`. SARFAR cannot beat a score of 100 out of 100 there. It can only stop losing on cost.
- The place where SARFAR can be measurably better is what happens when something is wrong: bad data,
  a mixed currency, a rounding nobody chose. Python does nothing there. SARFAR does part of it today.

## 6. Proposed changes (waiting for approval, nothing is built)

1. **Strings are plain values.** Passing a string, or reading one out of a list or struct, never moves
   it. Removes 26 of the 77 failed first attempts.
2. **Fix the early-return bug.** A value returned inside an `if` is not moved for the code after the
   `if`. Removes 18 of 77.
3. **Money arithmetic that says how it rounds, so money never has to be unwrapped.** A direct form for
   "money times a rate, rounded commercially", for dividing, for a share of an amount, and a `split`
   that names where left-over cents go. Plain `money * decimal` stops rounding silently. This targets
   the wrong result in t09, the half-to-even trap, and the currency probe (44% today).

Changes 1 and 2 remove 44 of the 77 failed first attempts (57%). Change 3 is chosen for safety, not for
the count. Next in line by count: the borrow rules on lists and maps (14), `xs.push(v)` (5), functions
with no return value (4), and a date type.

After the changes, the rerun uses new tasks written by agents that have not seen this analysis.

## 7. Cost of this benchmark

- Model runs: 400 runs, 491 calls, $6.38 at API prices (Sonnet $5.66, Haiku $0.72).
- Writing and checking the 14 new tasks with subagents: about 1.08 million tokens (Opus 5.5 and Fable 5.2).
