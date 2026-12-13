# Accounting benchmark: SARFAR vs Python

This benchmark measures how safely an AI model writes money and accounting logic in SARFAR, compared with Python using `decimal`. Each task is solved by the same model, `claude-sonnet-5-5`, in both languages.

- `tasks/<id>/`: each task has these files:
  - `spec.md`, the text the model sees;
  - `sig.sfr` and `sig.py`, the required declarations;
  - `cases.json`, with the public examples (shown to the model) and the hidden tests (never shown);
  - `ref.sfr` and `ref.py`, the reference solutions;
  - `io.py`, which says how the test program calls the function;
  - `meta.json`, which gives the suite: `baseline` or `main`.
  
  The main tasks also have `rules.md`, which lists the rules the hidden tests check, notes where each rule comes from, and flags rules that could reasonably go either way.
- `cards/`: the reference card each language gets.
- `harness.py check-refs`: both reference solutions must pass every case.
- `harness.py run --reps N`: runs the model. For each run, the harness:
  1. runs `claude -p` in a fresh empty directory, with no tools, no MCP servers, no setting sources, and auto-memory off;
  2. gives the model feedback from the public examples, for at most 5 attempts;
  3. runs the hidden tests on every attempt.
- `report.py results/<run>`: prints a summary for each suite.

Metrics:
- first-try pass;
- the number of model calls;
- the final hidden pass;
- **silent wrong**: the final program passed the public examples, ran without any error, and gave a wrong result on at least one hidden test;
- tokens and cost at API prices.
