# t48 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | `standard` and `reduced` codes: the supplier charges tax at the code's rate. `exempt`: tax 0. `reverse_charge`: tax at the code's rate on the base, declared by us, not charged by the supplier. | Ticket (the list of kinds) | No |
| R2 | The rate is the version in force on the delivery date, not on the invoice date. | Ticket ("What decides is the rate in force on the delivery date, not the invoice date") | No |
| R3 | A version is in force from `valid_from` to `valid_to`, both days included; no `valid_to` means open-ended. | Ticket ("valid from its `valid_from` date up to and including its `valid_to` date; the current version has no `valid_to`") | No |
| R4 | A line whose code is not in the table, or has no version in force on the delivery date: reject the invoice. | Ticket | No |
| R5 | Line amount = quantity × unit price; a negative quantity (return) reduces its code's totals. | Ticket ("Returned goods come as lines with a negative quantity") | No |
| R6 | Tax per code, never per line: once on the total of the code's net-priced lines (× rate / 100) and once on the total of its gross-priced lines (× rate / (100 + rate)), each rounded on its own, then added. | Ticket ("work it out once on the total of its net-priced lines … and once on the total of its gross-priced lines … Round each figure") | No. One test has both kinds of line on one code, where one rounding over both would give a cent less. |
| R7 | Rounding is commercial: half away from zero, also for negative amounts. | Ticket ("rounded commercially") | Mild: commercial rounding is half away from zero. |
| R8 | Base of a code = net-priced total + gross-priced total − the tax contained in the gross-priced total (rounded as in R6). | Ticket ("The code's base is …") | No |
| R9 | On `exempt` and `reverse_charge` codes a gross price holds no tax: the full amount is base; the reverse-charge tax is then worked out on that base. | Ticket ("Exempt and reverse-charge lines carry no tax, so for them a gross price is simply the net price"; "at the code's rate on the net amount") | No |
| R10 | One tax line for every code used on the invoice, in the order of first use on the lines, also when its base is 0.00. | Ticket ("one tax line for each tax code used on the invoice, in the order in which the codes first appear") | No |
| R11 | Net total = sum of bases; tax charged = tax of `standard` and `reduced` codes; reverse-charge tax = tax of `reverse_charge` codes; amount payable = net total + tax charged (the reverse-charge tax is not paid to the supplier). | Ticket | No |
