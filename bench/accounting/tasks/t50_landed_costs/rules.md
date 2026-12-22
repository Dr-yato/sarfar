# t50 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Bases: freight and storage by `weight_kg`, insurance and customs duty by goods value (quantity × unit price), handling by quantity. | Ticket (the list of kinds) | No |
| R2 | All charges of one kind are added up first, credit notes included, and each kind's total is spread once. Storage is a kind of its own, spread separately from freight. | Ticket ("Add up all the charges of a kind first and spread each kind's total once"; "as a kind of its own: it is not added to the freight") | No. One test (the full container) would differ if storage were added to freight; the ticket says it is not. |
| R3 | Storage = daily fee × max(0, days at the terminal − free days), where the arrival day and the pickup day both count (pickup − arrival + 1 calendar days). | Ticket ("both count as days at the terminal", with the 3rd-to-5th example) | No |
| R4 | A charge of a kind other than `freight`, `insurance`, `customs_duty`, `handling`: reject. | Ticket | No |
| R5 | Each kind is spread by the largest remainder method: exact shares cut down to the cent, the missing cents one each to the lines with the largest cut-off part, ties to the line higher up. The shares add up to the kind's total. | Ticket ("cut it down to whole cents, and then give the cents still missing, one each, to the lines that lost the most…") | No |
| R6 | Ties in the cut-off part go to the line higher up on the receipt. | Ticket ("on a tie, the line higher up on the receipt") | No |
| R7 | A line with zero value gets no value-based charges but its share of weight- and quantity-based charges. | Ticket ("A free sample has no value …") | No |
| R8 | Unit cost = landed cost (in cents) / quantity, rounded half away from zero to four places. | Ticket ("the landed cost divided by the quantity, rounded commercially", "four decimal places") | Mild: commercial rounding is half away from zero. |
| R9 | Landed cost = goods value + charges; total charges = all kinds incl. storage; total landed = all goods values + total charges. | Ticket | No |
