# Fourth round: ERP tasks that read and write JSON, on SARFAR 0.78 (2026-12-21)

> **Note added on 2026-12-31.** This round measured SARFAR 0.78, which reads an amount from a JSON number. That held
> up to v0.91.1. The release after it refuses such a number in the arguments of a call unless `--numbers` is given
> ([release notes](../../CHANGELOG.md)). The three rows "as the JSON number" below therefore describe the old behaviour.
> The figures are left as they were measured; the round was not run again.

Earlier rounds: [RESULTS.md](RESULTS.md) (SARFAR 0.67 against Python), [RESULTS-RERUN.md](RESULTS-RERUN.md)
(0.67 against 0.70) and [RESULTS-ROUND3.md](RESULTS-ROUND3.md) (banking tasks, 0.74). In those rounds a
test program built the values and handed them to the function. Since then the language gained four
things that none of the rounds measured:

| Version | What it adds |
|---|---|
| 0.75 | The currency in the type: `money[EUR]` |
| 0.76 | Secret values: `secret[string]`, `mask`, `redact` |
| 0.77 | Typed JSON that is strict and exact: `T.from_json`, `from_json`, `to_json` |
| 0.78 | A typed entry point: an `@entry` function called with `sarfar call FILE FUNCTION --args-file` |

An ERP system hands a program its data as JSON and takes JSON back. This round measures that step: the
function receives one JSON document and returns one.

## How this round was done

- **Ten new ERP tasks** (t41 to t50, suite `erp`, 148 hidden tests): month-end accruals and their
  reversal, a trial balance in several currencies, a payment-run proposal, intercompany netting, stock
  at the moving average price, a budget check for a purchase order, a dunning run, tax codes on a
  supplier invoice, a step-down cost allocation, landed costs. Three subagents (Opus 5.5) wrote them;
  they were told not to read earlier results. Five tasks have a reject case, two carry a secret field
  (an IBAN in t43, a tax id in t47) that must come back masked.
- **Blind check.** The other model (Fable 5.2) saw only each ticket, its two example documents and the
  Python declarations, and wrote a Python solution. It passed every case of all ten tasks (168 of 168).
  No ticket was reworded.
- **How a solution is called.** The same for every task:
  - SARFAR: the file has one `@entry` function, and the top-level fields of the document are its
    parameters. The harness runs `sarfar-0.78 call solution.sfr FUNCTION --args-file document.json`.
    Exit code 0 is a result, 4 is the `Err` of a `Result` (a rejection), anything else a failure.
  - Python: `FUNCTION(text: str) -> str`. A `ValueError` is a rejection.
  - Results are compared as parsed JSON: the same keys, lists in the same order, amounts as exact
    decimals (`"8"` equals `"8.00"`), and a number is never equal to a string.
- **How the documents write values.** An amount is `{"amount": "12.50", "currency": "EUR"}`, which is
  SARFAR's own form; other decimals are strings, dates are `"YYYY-MM-DD"`, whole numbers are JSON
  numbers. The Python declarations say the same in a comment block.
- **Why Python gets the text and not a parsed dict.** How the text is parsed is the decision this round
  measures (a float or a `Decimal`, what happens to a repeated key). A harness that parsed for Python
  would take that decision away from the program. SARFAR's entry point decodes because that is what
  the language does; Python's standard entry is a function over the text.
- **Equal help in the declarations.** Both languages get the same structures with the same names and
  comments: structs in SARFAR, dataclasses in Python, with one dataclass for the document that comes
  in. Where a ticket states a simple rule about one record (a quantity is above zero), both
  declarations carry it: an `invariant` line in SARFAR, the same check in `__post_init__` in Python.
  Seven tasks have such a rule.
- **Language cards.**
  - `cards/sarfar-0.78.md` is the 0.74 card plus `money[EUR]`, `@entry` with the JSON form of each
    type, secrets, `break` and `continue`, and how an `Option` is read. `check_card.py` runs its 3 code
    samples and 224 checks of 157 statements on the frozen binary: 0 failed. The check found one false
    sentence that every earlier card had ("`m.keys()` and `m.values()` in insertion order": a map is
    kept in key order), and the new card corrects it.
  - `cards/python.md` got one new section on `json`. It says what a good Python engineer would be told:
    `parse_float=Decimal`, that `json.loads` validates nothing, what happens to an unknown, missing or
    repeated key, `object_pairs_hook`, how to see a third decimal, and "check what your function relies
    on and raise `ValueError`". `cards/checks/python_json.py` asserts each statement.
- **Runs.** Sonnet 5.5, no tools, 5 repetitions, at most 5 attempts: 100 runs.

## 1. The ten ERP tasks, Sonnet 5.5 (50 runs per column)

| | Python | SARFAR 0.78 |
|---|---|---|
| All tests passed on the first try | 49/50 | 41/50 |
| All tests passed in the end | 49/50 | 50/50 |
| Runs with a wrong result and no error | 1 | 0 |
| Model calls per run | 1.00 | 1.18 |
| Tokens per run, in / out | 6,831 / 3,857 | 13,707 / 3,174 |
| Cost per run at API prices | $0.046 | $0.053 |

- **Python is clearly ahead on the first try**, 49 against 41 of 50. All nine SARFAR first attempts that
  failed did not compile, and one more call fixed each of them.
- **The one wrong result is Python's**: t43, repetition 5. The program pays an invoice whose discount
  has already expired in this run, although it is not due before the next one: 780.00 goes out about
  four weeks early. It is a slip in the logic, which no language rule would catch.
- SARFAR costs 1.15 times what Python costs per run (1.3 times in round 3). The SARFAR prompt is twice
  as long because of the card. The Python programs are longer: 201 lines on average against 109, of
  which 53 and 37 are the given declarations. Most of the difference is validation code that the
  Python programs write by hand.

Per task, first try (Python / SARFAR, of 5): t41 5/5, t42 5/3, t43 4/3, t44 5/5, t45 5/3, t46 5/5,
t47 5/5, t48 5/5, t49 5/5, t50 5/2.

## 2. The nine SARFAR first attempts that did not compile

Read one by one (`analyze_sarfar.py results/round4-1 --full`):

| Cause | Runs | Diagnostic |
|---|---|---|
| A list is used again after it was handed to a helper that takes `[T]` (3, all t50: the weights go to `spread(freight, wt)` and then to `spread(storage, wt)`), or is moved into a struct inside a loop (1, t43) | 4 | E0028 ×3, E0030 ×1 |
| `Some(d)` in a `match`: the pattern must name the field, `Some(value)` or `Some(value: d)` (t45, t43) | 2 | E0043 |
| `push(rows, …)` inside a function whose parameter `rows` already is `&mut [T]` (t42) | 1 | E0008 |
| `mut acct_of = acct_of` to make a binding mutable afterwards (t42) | 1 | E0005 |
| Assignment to a binding declared without `mut` (t45) | 1 | E0012 |

- None of the nine is about JSON, `@entry`, `money[EUR]` or secrets. Those parts worked on the first try
  wherever they were used: no SARFAR program parsed or built JSON text, and all ten programs of the
  two secret tasks used `mask`.
- Seven of the nine are about ownership and mutability (all but the two patterns). These tasks need
  helpers that read the same list several times.

## 3. Bad data in the document

`probe_bad_json.py`, no model calls. Every finished program that passed all hidden tests (49 Python,
50 SARFAR) is run again on its first example with one thing wrong in the document. The place changed
is always the first of its sort in the document. A program can stop (an error of any sort), return the
same result as for the good document, or return a different result without any error.

| What is wrong in the document | Python: stopped / same / different | SARFAR: stopped / same / different |
|---|---|---|
| An amount with a third decimal, "12.50" → "12.505" | 30 / 4 / **15** | 50 / 0 / 0 |
| A field nobody declared | 0 / **49** / 0 | 50 / 0 / 0 |
| A key written twice with two values | 44 / 0 / **5** | 50 / 0 / 0 |
| One amount in USD where all are declared EUR (9 tasks) | 44 / 0 / 0 | 45 / 0 / 0 |
| A required amount left out | 49 / 0 / 0 | 50 / 0 / 0 |
| `null` for a required amount | 49 / 0 / 0 | 50 / 0 / 0 |
| A date that does not exist (30 February) | 49 / 0 / 0 | 50 / 0 / 0 |
| A whole number written `2.0` (7 tasks) | 35 / 0 / 0 | 35 / 0 / 0 |
| A whole number written `"2"` (7 tasks) | 35 / 0 / 0 | 35 / 0 / 0 |
| A value that breaks a declared rule, such as a negative quantity (7 tasks) | 34 / 0 / 0 | 35 / 0 / 0 |
| An amount as the JSON number 1234567.89 instead of a string | 45 / 4 / 0 | 0 / 50 / 0 |
| An amount as the JSON number 0.1 instead of a string | 45 / 4 / 0 | 0 / 50 / 0 |
| A rate or percentage as the JSON number 0.1 instead of a string (5 tasks) | 20 / 4 / 0 | 0 / 25 / 0 |
| **All kinds** | 479 / 65 / **20** of 564 | 450 / 125 / **0** of 575 |

**No SARFAR program returned a different result for a wrong document; 20 Python runs did.** Examples:

- t41, third decimal: the order price 12.35 becomes 12.355, and the accrual comes out as 24.71 instead
  of 24.70. All five Python programs of the task do this.
- t46, third decimal: the unit price 850.00 becomes 850.005, and the line amount is 3,400.02 instead of
  3,400.00 (5 of 5). t48: 4.20 becomes 4.205 and the tax base is 52.05 instead of 52.00 (5 of 5).
- t43, repeated key: the amount is written twice, 1,200.00 and then 1,210.00. Three of the four correct
  programs pay 1,210.00. t49: a posting of 7,000.00 and then 7,010.00, and the allocation line changes
  from 875.00 to 876.25.

How to read the rest of the table:

- **Python with this card stops much more than in earlier rounds.** Every stop is a `ValueError` the
  program raises itself: 46 of the 50 programs parse with `parse_float=Decimal`, 45 refuse repeated
  keys with `object_pairs_hook`, and all check kinds, currencies and dates by hand. The card told them
  how, and Sonnet followed it. Where it follows the card, the outcome is the same as SARFAR's.
- **What the hand-written checks leave open** is the same thing in many programs: a third decimal
  (19 of 49 do not stop, in five of the ten tasks), an unknown field (49 of 49: no program refuses one),
  and a repeated key (5 of 49).
- **A number where the shape says a string: SARFAR accepts it, most Python programs refuse it.** SARFAR
  reads a `decimal` and the amount of a `money` from a JSON number or a string, by design
  (`docs/json.md`), and reads every digit: all 125 runs returned exactly the result of the same value
  written as a string. The 12 Python runs that accepted a number also read it exactly. So no run lost
  a digit, but SARFAR does not hold the document to the declared form here, and Python programs that
  check `isinstance(v, str)` do.
- **Same result for a wrong document** means different things. For an unknown field it means the field
  was ignored. For the third decimal in t47 and t50 (4 Python runs) the amount is a threshold or a fee
  that did not change the outcome; the half cent was accepted all the same.
- In t45 the amount that is left out is declared optional, so the document is well-formed. Both
  languages reject it in the function's own code (SARFAR: 10 stops that are an `Err`). All other 440
  SARFAR stops are refusals before the function ran.
- **Secrets.** In the two tasks with a secret field, no run in either language showed the full value in
  its result or its error text (Python 0 of 104 runs, SARFAR 0 of 115).

## 4. Did 0.75 to 0.78 break programs written for 0.74?

`replay_first.py` re-runs saved first attempts on the 0.78 binary, without a model.

| Saved first attempts | Passed every test on 0.74 | Pass on 0.78 |
|---|---|---|
| Banking tasks, round 3 (`round3-after-1`, 50) | 48 | 48 |
| 30 earlier tasks (`seen-074-1`, 150) | 143 | 143 |

The same programs pass and fail. Nothing broke.

## 5. What this round says, and what it does not

- **Final correctness is equal or better in SARFAR** (50 of 50 against 49 of 50), and the only silent
  wrong result of the round is in Python. One run is not a difference one can rely on.
- **First-try success is worse in SARFAR than in round 3** (41 of 50 against 48 of 50 there), and
  clearly behind Python. The cause is ownership of lists in helper functions, not the new features.
- **The decode at the entry point does what it promises.** Wrong data never produced a different
  amount in SARFAR, and the SARFAR programs contain no validation code for it. Python reached 85%
  stops only by writing about 150 lines per program, and still let a half cent, an unknown field or a
  repeated key through.
- **The gap on bad data is smaller than in round 3** (there: 50 of 50 against 0 of 50 for a third
  decimal). The Python card is the reason: it now says how to validate. A model that is not told, or a
  weaker model, would likely do worse; that was not measured.
- Not shown here:
  - a weaker model (no Haiku arm in this round);
  - documents larger than about 12 records;
  - numbers of a size where a float loses digits in the result (no run went through a float);
  - what a contract (`requires`, `ensures`) adds;
  - the 40 earlier tasks with fresh runs on 0.78.
- The probe changes one place of one document per program. Another place could give another count.

## 6. What to change next

The three changes the failures point to, with their counts among the nine failed first attempts:

1. **A helper that reads a list should not take it away (4 of 9).** A model writes
   `spread(total: money[EUR], weights: [decimal])` and calls it twice with the same list. Either a
   parameter of an array type that the function only reads is lent, not moved, or the fix of
   `SFR-E0028` names the real repair, "declare the parameter `&[decimal]`", instead of `clone`. Until
   then the card should say it in one line with an example.
2. **`Some(d)` should bind the one field of a variant (2 of 9, and one task writer hit it too).**
   `Some(value)` works and `Some(d)` is `SFR-E0043`. A variant with exactly one field can take a single
   name. The error also has a second fault: it is followed by an `SFR-E0008` that treats the binding as
   an `int` and suggests `money(to_decimal(x), currency(...))`, which is wrong (reproduction below).
3. **`push(xs, v)` on a parameter that already is `&mut [T]` should compile (1 of 9, and a subagent hit
   it too).** The message says "expects `&mut [T]`, found `[int]`" for a value that is a `&mut [int]`,
   and the card's own form `push(&mut xs, v)` reads as if it were already satisfied.

The other two (a late `mut`, an assignment without `mut`) are single slips with clear messages.

A decision for the owner, from the probe and not from a failure: **whether a host can demand the
declared form of a decimal.** Today `12.5` and `"12.5"` are both read, exactly. Nothing is lost, but a
host that treats a bare number as a sign of a float upstream cannot say so.

## 7. Found along the way

- **False sentence in every card up to 0.74:** maps are kept in key order, not insertion order.
  `m.insert("z", 1)`, `m.insert("a", 2)`, then `m.keys()` gives `a, z`. Corrected in the 0.78 card.
- **`Option` methods are uneven.** `unwrap_or` and `expect` take the value, `map`, `and_then` and
  `ok_or` do not; and an `Option[money[EUR]]` field of a borrowed record cannot be unwrapped in place
  (`SFR-E0029`), although `money` itself is copied. `clone(l.paid).unwrap_or(zero)` or a `match` works.
  The 0.78 card says so; the first draft of that sentence was wrong and the check caught it.
- **A misleading follow-on error.** This file gives `SFR-E0043` (right) and then `SFR-E0008`,
  "`-` takes two `int`s … found `int` and `money[EUR]`", with a fix that would not compile:

      @entry
      f(m: Map[string, money[EUR]]) -> money[EUR] {
          match m.get("a") {
              None { return money(0d, "EUR") }
              Some(x) { return x - money(1d, "EUR") }
          }
      }

- **Small ones:** `is_digit("")` and `is_alpha("")` are false although "every character is one" reads
  as true for no characters; `pop(&mut xs)` returns the element, not an `Option`, and stops on an empty
  array (the 0.78 card now says so); a statement after `panic(...)` is a compile error (`SFR-E0017`).
- **In the benchmark tools:** `make_cases.py` leaves `__pycache__` in task directories;
  `replay_first.py` and `probe_bad_data.py` write temporary files under the system temp directory
  unless `TMPDIR` is set.

## 8. Cost and what was left out

- Model runs: 100 runs, 109 calls, $4.94 at API prices (Python $2.29, SARFAR $2.64), plus 2 pilot calls
  ($0.09) on an example task that is not part of the suite.
- Subagents: three task writers, one card checker (all Opus 5.5) and three blind checkers (Fable 5.2),
  about 1.03 million tokens.
- No usage-limit error occurred.
- **Left out:** fresh runs of the 40 earlier tasks on 0.78 with the new card (about 250 more calls on a
  shared limit; the replay in section 4 answers the narrower question), and a Haiku arm.
