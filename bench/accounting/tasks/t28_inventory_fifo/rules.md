# t28 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A lot's unit cost is its invoice amount / its units, not rounded. | Ticket ("Don't round the unit cost") | No |
| R2 | A sale takes units from the oldest lot that still has units, then the next, in the order the lots came in. | Ticket ("first in, first out"; "from the oldest lot that still has units") | No |
| R3 | Units taken from a lot without emptying it cost units × the lot's unit cost (invoice amount / units bought), rounded commercially to the cent, once per lot a sale takes from. It is not the average of the value left in the lot. | Ticket ("units × that lot's unit cost, rounded commercially to the cent") | No. Within one sale only the last lot it touches can be taken in part, so rounding per lot or per sale is the same thing except through R4. |
| R4 | When a sale takes the last units of a lot, it takes the value left in that lot, so a used-up lot is at exactly 0.00. | Ticket ("takes whatever value is still left in that lot instead") | No |
| R5 | A sale for more units than are in stock (purchased and returned units still on hand) rejects the whole month. A sale of exactly the stock on hand is allowed. | Ticket ("more units than are in stock, reject the whole month") | No |
| R6 | A return becomes a new lot at the moment of the return: behind every lot that came in before it, ahead of every later purchase. | Ticket ("go back on the shelf as a new lot, at the moment of the return") | No |
| R7 | A return is valued at its sale's cost × units returned / units sold, rounded commercially to the cent. That is the new lot's value (its unit cost is that value / its units), and it comes off the cost of sales. | Ticket ("the cost of the sale × units returned / units sold") | No |
| R8 | A return belongs to the sale it names, which need not be the latest sale. | Ticket ("Each return says which sale it belongs to") | No |
| R9 | Commercial rounding is half away from zero (half up for these positive amounts). | Standard practice | Mild. Banker's rounding fails two tests (5.005 at R3 and at R7). |
| R10 | Cost of sales = all sale costs − all return values. Closing stock = units and value left in all lots. | Ticket | No |
