# Accounting benchmark: SARFAR vs Python

This benchmark measures how safely an AI model writes money and accounting logic in SARFAR, compared with Python using `decimal`. Each task is solved by the same model, `claude-sonnet-5-5`, in both languages.

- `tasks/<id>/`: each task has these files:
  - `spec.md`, the text the model sees;
  - `sig.sfr` and `sig.py`, the required declarations;
  - `cases.json`, with the public examples (shown to the model) and the hidden tests (never shown);
  - `ref.sfr` and `ref.py`, the reference solutions;
  - `io.py`, which says how the test program calls the function;
  - `meta.json`, which gives the suite (`baseline` or `main`) and, in `flag_tests`, the hidden tests that hinge on a rule that could go either way;
  - `gen.py` (t07 onward), the input rows of the cases and the rules each hidden test checks.
  
  The main tasks also have `rules.md`, which lists the rules the hidden tests check, notes where each rule comes from, and flags rules that could reasonably go either way.
- `cards/`: the reference card each language gets.
- `harness.py check-refs`: both reference solutions must pass every case.
- `harness.py run --reps N`: runs the model. For each run, the harness:
  1. runs `claude -p` in a fresh empty directory, with no tools, no MCP servers, no setting sources, and auto-memory off;
  2. gives the model feedback from the public examples, for at most 5 attempts;
  3. runs the hidden tests on every attempt.
- `report.py results/<run>`: prints a summary for each suite, with and without the flagged tests.
- `analyze_sarfar.py results/<run>`: re-checks every SARFAR attempt that did not compile and groups the diagnostics.
- `probe_bad_data.py results/<run>`: runs the finished programs on bad money data (no model calls).
- `make_cases.py` builds `cases.json` from the Python references, and `make_tasks_md.py` writes `TASKS.md`.
- `BENCH_MODEL` selects another model for a separate run. The main runs use Sonnet 5.5.

Results and the analysis are in `RESULTS.md`.

## The fifth round (SARFAR 0.91.1, contracts against equivalent checks)

`RESULTS-ROUND5.md` reports it, `PLAN-ROUND5.md` was committed before its tasks existed, and `FREEZE-ROUND5.txt`
holds the SHA-256 of all it uses: the harness runs it only as it was frozen. Tasks t51 to t60 (suite `rules`) are
called like those of round 4. Their declarations carry a reviewer's rules on both sides, as contracts in SARFAR and as
checks that are already called in Python. They are in `tasks/` and not in `TASKS.md`.

    export SARFAR_BIN=/path/to/sarfar-0.91.1 SARFAR_CARD=$PWD/cards/sarfar-0.91.md PYTHON_CARD=$PWD/cards/python-5.md
    python3 -I harness.py run --reps 5 --tasks t51_shipment_invoices,... --out results/<run>
    python3 -I report_rules.py results/<run>

## The fourth round (SARFAR 0.78, ERP tasks that read and write JSON)

`RESULTS-ROUND4.md` reports it. Tasks t41 to t50 (suite `erp`) were written for it. They are called in a
new way (`"mode": "json"` in meta.json): the function receives one JSON document and returns one.

- SARFAR: the solution has one `@entry` function whose parameters are the fields of the document, and the
  harness runs `sarfar call solution.sfr FUNCTION --args-file document.json`. Exit code 0 is a result, 4
  the `Err` of a `Result` (a rejection), anything else a failure.
- Python: `FUNCTION(text: str) -> str`; a `ValueError` is a rejection.
- Amounts are written `{"amount": "12.50", "currency": "EUR"}`, other decimals as strings, dates as
  `"YYYY-MM-DD"`. Results are compared as parsed JSON, amounts as exact decimals (`harness.same_json`).
- A JSON task has no `io.py`; `gen.py` holds the documents, and the prompt shows the two public documents
  after the ticket.

    SARFAR_BIN=/path/to/sarfar-0.78 SARFAR_CARD=$PWD/cards/sarfar-0.78.md python3 -I harness.py run --reps 5 --tasks t41_accrual_reversal,... --out results/round4-1
    SARFAR_BIN=/path/to/sarfar-0.78 python3 -I probe_bad_json.py results/round4-1
    SARFAR_BIN=/path/to/sarfar-0.78 python3 -I check_card.py cards/sarfar-0.78.md
    python3 -I cards/checks/python_json.py

`probe_bad_json.py` runs every finished, fully correct program again on its first example with one thing
wrong in the document (13 kinds; no model calls). `check_card.py` runs every code sample and every
checked statement of a SARFAR card on the binary (`cards/checks/`).

## The third round (SARFAR 0.74, banking tasks)

`RESULTS-ROUND3.md` reports it. Tasks t31 to t40 (suite `holdout2`) were written for it; the SARFAR arms
use `cards/sarfar-0.70-text.md` and `cards/sarfar-0.74.md`.

## The rerun (after SARFAR 0.68 to 0.70)

`RESULTS-RERUN.md` reports it. Tasks t21 to t30 (suite `holdout`) were written for it. To compare two
SARFAR versions on the same tasks, give each run its binary and the card that goes with it:

    SARFAR_BIN=/path/to/sarfar-0.67 python3 -I harness.py run --reps 5 --tasks t21_payroll_net_pay,... --out results/rerun-before-1
    SARFAR_BIN=/path/to/sarfar-0.70 SARFAR_CARD=$PWD/cards/sarfar-0.70.md python3 -I harness.py run --reps 5 --langs sarfar --tasks ... --out results/rerun-after-1

`replay_first.py results/<run>` re-runs the saved first attempts of a run on the binary in `SARFAR_BIN`
without calling a model. `cards/sarfar-0.70-text.md` is the 0.70 card plus the text functions; it was
used only for the side check on t23.

Metrics:
- first-try pass;
- the number of model calls;
- the final hidden pass;
- **silent wrong**: the final program passed the public examples, ran without any error, and gave a wrong result on at least one hidden test;
- tokens and cost at API prices.
