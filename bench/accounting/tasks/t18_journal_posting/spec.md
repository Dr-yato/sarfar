# Ticket GL-57: Post the subsidiaries' journal batches and return the account balances

**From:** General Ledger

At month end the subsidiaries send us their journal entries as one batch. We post the batch to the group ledger, which is kept in EUR, and we need the balance of each account from that batch.

Every entry has debit lines and credit lines, all in the entry's own currency. An entry whose debits and credits do not add up to the same amount in that currency is a mistake at the subsidiary. In that case we post nothing from the batch: reject the whole batch so it can go back to them.

An entry in a foreign currency comes with the rate to use, in EUR per unit of the entry's currency (EUR entries have rate 1). We book every line in EUR: the line amount times the rate, rounded commercially to the cent. Because each line is rounded on its own, an entry that balances in its own currency can be a cent or two out of balance in EUR, and a long entry a little more. We book that difference to the rounding differences account, on the side that makes the entry balance in EUR: if the debits come out higher, the difference is credited to the rounding account, and the other way round.

Give us the balance of each account after the whole batch, sorted by account number, with its side: `D` when the account's debits are higher than its credits, `C` when the credits are higher. Leave out accounts whose balance is zero.

## Examples
Example 1. Rounding differences account 6990. One entry in EUR:
- debit account 1400, 1,190.00;
- credit account 8400, 1,000.00;
- credit account 3806, 190.00.

Result: 1400 D 1,190.00; 3806 C 190.00; 8400 C 1,000.00.

Example 2. Rounding differences account 6990. Two entries.

Entry in USD at 0.92:
- debit account 6300, 250.00;
- credit account 1600, 250.00.

Entry in EUR:
- debit account 1600, 100.00;
- credit account 1200, 100.00.

Result: 1200 C 100.00; 1600 C 130.00; 6300 D 230.00.
