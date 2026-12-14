# t08 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A seller's item value is the sum of quantity × unit price over all its items, wherever they sit in the basket. | Ticket | No |
| R2 | Commission = 15% of the seller's full item value, rounded commercially to the cent, but at least 2.00, once per seller per order (not per item). The voucher does not reduce it. | Ticket ("at least 2.00 per seller per order"; "sellers are paid on their full item value") | No |
| R3 | The voucher is split between sellers in proportion to item value with the split rule R6/R7. It does not reduce the payout; the platform carries it. | Ticket | No |
| R4 | Payment fee = 1.2% of what the customer paid (sum of item values − voucher), rounded commercially to the cent, plus 0.25. | Ticket | No |
| R5 | The fee is split in proportion to what the customer paid per seller: item value − that seller's rounded voucher share. Splitting by item value differs by a cent in one test. | Ticket ("item value less the seller's voucher share") | No |
| R6 | Split rule: each share is rounded down to the cent; the missing cents go one each to the shares with the largest rounding loss. | Ticket | No. This is the largest-remainder method. |
| R7 | On equal rounding losses the lower seller number gets the cent first, whatever the basket order. | Ticket | No |
| R8 | Sellers are listed by seller number, not in basket order. | Ticket ("by seller number") | No |
| R9 | Payout = item value − commission − fee share. Platform net = total commission − voucher, which can be negative. Payouts + platform net + fee = what the customer paid. | Ticket | No |
| R10 | Commercial rounding is half away from zero. | Standard practice | Mild. Banker's rounding fails two tests. |
