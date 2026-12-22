# Ticket GL-305: Trial balance for the period close, in each currency

**From:** Group Accounting, General Ledger

Our treasury ledger is kept in the currency of each transaction. One account can hold euros, dollars and yen side by side, and nothing is converted in this ledger. For the period close we need its trial balance, currency by currency.

You get the period (its first and last day both belong to it), the opening balances at the start of the period for each account and currency, and the journal entries of the ledger extract.

- Only posted entries dated in the period count. The extract also holds entries dated just before or after the period, which belong to other closes (the opening balances already contain the earlier ones), and parked entries, which are drafts that someone is still working on.
- Before we trust the figures, every posted entry of the period must be in one single currency, and its debits must equal its credits in that currency. If even one entry fails this, the extract is damaged: reject the trial balance so that it goes back to IT.
- Corrections are sometimes posted as red storno: the correcting line stays on the side of the original line, with a negative amount. It reduces that side's turnover of the account instead of adding to the other side.
- For each account and currency, give the opening balance, the debits and the credits of the period, and the closing balance, which is the opening balance plus the debits less the credits. Balances are signed: a debit balance is positive, a credit balance negative. Leave out an account whose opening balance is zero and which has no postings in the period; an account that had postings stays in, even when it closes at zero.
- The rows are in order of account number, and the currencies of one account in alphabetical order of their code.
- Then, for each currency in the trial balance, in alphabetical order of the code, the total debits and the total credits of the period, which must agree. Last, the number of entries posted in the period.

## Examples
Example 1. Period 2026-11-01 to 2026-11-30. Opening balances: 1200 EUR 10,000.00; 1210 USD 5,000.00; 3000 EUR -10,000.00; 3000 USD -5,000.00.
- JE-1, posted 2026-11-05: debit 6000 EUR 1,500.00, credit 1200 EUR 1,500.00.
- JE-2, posted 2026-11-20: debit 1210 USD 2,000.00, credit 8000 USD 2,000.00.

Result (opening, debits, credits, closing):
- 1200 EUR: 10,000.00; 0.00; 1,500.00; 8,500.00
- 1210 USD: 5,000.00; 2,000.00; 0.00; 7,000.00
- 3000 EUR: -10,000.00; 0.00; 0.00; -10,000.00
- 3000 USD: -5,000.00; 0.00; 0.00; -5,000.00
- 6000 EUR: 0.00; 1,500.00; 0.00; 1,500.00
- 8000 USD: 0.00; 0.00; 2,000.00; -2,000.00

Totals: EUR debits 1,500.00, credits 1,500.00; USD debits 2,000.00, credits 2,000.00. 2 entries posted.

Example 2. Period 2026-11-01 to 2026-11-30. Opening balances: 1220 GBP 800.00; 3000 GBP -800.00.
- JE-7, posted 2026-11-12: debit 6100 GBP 250.00, credit 1220 GBP 245.00.

Result: rejected, because JE-7 does not balance.
