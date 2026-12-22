# t45 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Movements are processed and listed by posting date; the same date keeps the order of the document (a stable sort). | Ticket ("Work through the movements by posting date; movements with the same posting date keep the order of the document") | No |
| R2 | Every movement gets a line, also an invoice that changes nothing (0.00 and 0.00). | Ticket ("Return one line per movement") | No |
| R3 | An issue's value = stock value × units issued / units in stock, rounded half away from zero to the cent once; the price is not rounded first. Issuing the last units takes exactly the rest of the value. | Ticket ("the stock value × units issued / units in stock, rounded commercially to the cent. Don't round the average price first") | No |
| R4 | An invoice's difference = invoiced amount − the receipt's value. When the units in stock at that moment are at least the receipt's units, all of it goes to the stock. The comparison is with the whole stock of the material, not with what is left of that receipt. | Ticket ("If we still hold at least as many units in stock as the receipt brought in, the whole difference goes to the stock") and standard practice for moving average (no lots are tracked) | No |
| R5 | When the stock holds fewer units than were received: stock share = difference × units in stock / units received, rounded half away from zero; the price difference account gets the difference less that share. An empty stock: all to the price difference account. | Ticket | No |
| R6 | Differences can be negative (invoice below the receipt); the same rules hold with the sign, and rounding is away from zero. | Ticket, standard practice | Mild: commercial rounding of a negative half cent is away from zero. |
| R7 | An issue of more units than are in stock at that moment (in posting order) rejects the whole document. Issuing exactly the stock is allowed. | Ticket ("more units than we have in stock at that moment ... reject the whole month") | No |
| R8 | An invoice changes the value, never the units. | Ticket | No |
| R9 | The average price after a movement = value / units rounded half away from zero to the cent; null when no units are left. | Ticket | No |
| R10 | Commercial rounding is half away from zero (0.025 → 0.03, 12.625 → 12.63, -0.225 → -0.23). | Ticket ("rounded commercially") | Mild |
| R11 | Totals: `issued` is the sum of issue values as a positive amount; `price_differences` the signed sum of what went to the price difference account; closing units and value are those after the last movement. | Ticket | No |
