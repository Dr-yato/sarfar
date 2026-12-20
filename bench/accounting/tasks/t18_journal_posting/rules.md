# t18 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | An entry must balance in its own currency: the sum of its debit lines equals the sum of its credit lines, exactly. The check is not done on the EUR amounts, and no tolerance applies. | Ticket ("do not add up to the same amount in that currency") | No. An entry that is off by 1 yen or 1 US cent is rejected even when its EUR amounts agree or differ by only a cent. |
| R2 | One entry that does not balance rejects the whole batch. Each entry is checked on its own; batch totals that agree are not enough. | Ticket ("we post nothing from the batch") and standard practice (every journal entry balances) | No |
| R3 | Each line is booked in EUR as amount × rate, rounded to the cent half away from zero. Each line is rounded on its own, not the total per account or per entry. | Ticket ("the line amount times the rate, rounded commercially to the cent"; "each line is rounded on its own") | Mild: "commercially" means half up. Banker's rounding fails two tests. |
| R4 | When the EUR debits and credits of an entry differ after rounding, the difference is booked to the rounding differences account, whatever its size. | Ticket | Mild. The ticket says "a cent or two … a long entry a little more" and names no upper limit. One test has 0.03 on an eight-line entry. |
| R5 | Side of the difference: EUR debits higher means a credit to the rounding account; EUR credits higher means a debit. | Ticket | No |
| R6 | Balance of an account = its EUR debits − its EUR credits over the whole batch. Side `D` when positive, `C` when negative; the amount is shown positive. Accounts are listed in ascending order of account number, compared as numbers. | Ticket | No |
| R7 | An account whose balance is zero is not listed. This includes the rounding account when its differences cancel. | Ticket | No |
| R8 | The rounding account is listed like any other account, at its place in the order. Its number is an input. | Ticket and the declarations | No |

Not tested: whether the rounding difference is booked per entry or once for the batch. Both give the same balances.
