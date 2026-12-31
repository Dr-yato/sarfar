# Plan of the fifth round: rules as contracts against the same rules as Python checks

Written on 2026-12-31, before any task of the round existed and before any model run. What is
decided here is not changed after the first run; anything that has to be is listed in the results under
"Deviations".

## The question

A person writes the rules of a task next to the code. The same model then writes the program, once in
SARFAR, where the rules are contracts (`invariant`, `requires`, `ensures`), and once in Python, where the
same rules are checks that are already written and already called. Does either language give fewer wrong
results that nobody notices, and at what price?

Earlier rounds could not answer it: no declaration had a `requires` or an `ensures`, and in round 4 both
languages solved nearly everything (49 and 50 of 50), so the tasks were too easy to tell them apart.

## The two sides

| | SARFAR | Python |
|---|---|---|
| Version | 0.91.1, built from `c91692a` (`main`), one frozen binary | the Python 3 of the machine, standard library only |
| Model | the same model, prompt frame, and number of attempts | the same |
| Ticket | the same text, byte for byte | the same |
| Example documents | the same | the same |
| Rules about one record | `invariant` | the same condition in `__post_init__` |
| Rules about the request | `requires` | the same conditions in `check_request`, given |
| Rules about the result | `ensures` | the same conditions in `check_result`, given |
| Who calls the checks | the language | the given entry function, which the model must keep |
| What the model writes | the body, and helpers | reading the document, the computation, writing the result |

- A rule is on both sides or on neither. Each task has a table `checks.md` that pairs them one by one, and a
  script runs both on the same good and bad values.
- The rules are what a reviewer would write: properties (nothing is lost, no limit is passed, the parts add
  up), never the whole computation. A rule that gives the answer away is not used.
- Reading the JSON is part of the Python program, because it is part of the work in Python. The Python card
  says how to do it strictly, and the ticket lists, for both languages, what has to be refused.

## The tasks

Ten new tasks, t51 to t60 (suite `rules`), harder than t41 to t50: each has at least five business rules
that act on one another, a tempting wrong reading that a public example does not reveal, and a case where
the request must be refused for a business reason. A rule that could be read in two ways is decided in the
ticket. Each task has three public examples (one of them refused) and two groups of hidden tests:

- **business**: at least 14 well-formed documents;
- **bad input**: at least 6 documents that the ticket's section "What must be refused" covers: among them an
  amount finer than a cent, an unknown field, a key written twice, another currency, a missing field, a
  broken rule, and **an amount written as a JSON number**.

It is known before the round that SARFAR 0.91.1 reads an amount written as a number (`docs/json.md`), so it
will fail that one test in every task whatever the model writes. The test stays in, because the ticket is
right to ask for it, and it is counted against SARFAR. A fix is proposed separately and is not used here.

The tasks are written by subagents that are told not to look at earlier results. Another subagent, which sees
only the ticket, the examples and the declarations, solves each task blind in Python and in SARFAR. Where it
reads the ticket differently from the reference, the ticket is made clearer before the freeze, and the
results say which ones were.

## The freeze

Tasks, cards, harness, and this plan are committed and pushed, with the SHA-256 of every file and of the
SARFAR binary in `FREEZE-ROUND5.txt`, before the first model run. The harness refuses to run when a hash
differs. After that no task, test, card, or rule is changed. A task found to be wrong later is reported with
and without it, never dropped silently.

## The runs

- `claude-sonnet-5-5`: 10 tasks, 2 languages, 5 repetitions: 100 runs. This is the main result.
- `claude-haiku-5-5`: the same, 100 runs. A weaker model makes more mistakes, which is what the rules are
  there to catch.
- At most 5 attempts each. After a failed attempt the model sees what happened with the public examples.
- Every run counts. A run that hits an error of the harness or a usage limit is repeated and listed.

## What is counted

Each hidden test of the final program ends in one of these ways:

| Outcome | Meaning |
|---|---|
| correct | The right result, or refused where it had to be: a `ValueError` in Python, exit code 4 or 5 of `sarfar call` |
| stopped | No result, where there should have been one, or a stop of another kind. Somebody notices |
| **wrong** | A result that is wrong, or any result where the request had to be refused. Nobody notices |

Reported for each model and language, over the business tests and the bad-input tests apart, and never only as
one sum:

1. **Main measure: runs whose final program gives at least one wrong business result** (and passed the public
   examples).
2. Bad-input tests that gave a result instead of a refusal, by kind.
3. Runs with every business test correct, on the first attempt and in the end.
4. Mistakes that a rule caught: business tests that ended with a broken contract or a failed check.
5. Model calls, tokens, cost, and lines of code.

Each number is shown for both languages, whichever is better, and per task. Two proportions over runs are
compared with Fisher's exact test (two-sided); the five runs of one task are not independent, so the count of
tasks in which each language did better is given too. A difference that can be chance is called that.

## What this round cannot show

It has ten tasks, written by the project, and one vendor's models. The model knows Python from training and
SARFAR only from a card. Python with a validation library, with a type checker, or with tests of its own is
not measured, and neither is SARFAR without contracts.
