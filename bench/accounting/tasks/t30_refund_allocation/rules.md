# t30 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | The goods refund is unit price (VAT included) × units coming back now, per line. | Ticket ("the price paid for each unit that comes back") | No |
| R2 | Shipping is refunded, at 19%, only when after this return every unit of every line is back (earlier returns plus this one). If one unit is still with the customer, no shipping. | Ticket ("only when the whole order has come back, counting the earlier returns"; "shipping is at 19%") | No |
| R3 | If on any line the units back before plus now exceed the units ordered, the whole return is rejected. Exactly all remaining units is allowed. | Ticket ("cannot send back more units of a line than they still have") | No |
| R4 | The refund goes to the card first, then the gift card, then store credit, whatever order the payments are listed in. A method the order did not use is skipped. | Ticket | No |
| R5 | Each method takes at most what was paid with it less what was refunded to it before. | Ticket ("less what we have already refunded to the card"; "the gift card in the same way") | No |
| R6 | VAT per rate = gross refunded at that rate × rate / (100 + rate), rounded commercially to the cent once per rate on the total (shipping included at 19%), not per item. | Ticket ("per rate on the total refunded at that rate") | No. The rate formula cannot produce an exact half cent at 19% or 7%, so the half rule never matters. |
| R7 | The refunded amounts are returned in the order the payments are listed, 0.00 for a method that gets nothing. | Ticket | No |
