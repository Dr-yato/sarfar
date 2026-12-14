# t15 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | The percentages must add up to exactly 100 (compared exactly, no tolerance); otherwise the invoice is rejected. 12.5 + 37.5 + 50 is fine; 3 × 33.33 = 99.99 and 50.01 + 50 = 100.01 are rejected. | Ticket ("must add up to exactly 100 … reject … Don't scale the key") | No |
| R2 | Each net share = net × percent / 100, rounded to the cent on its own. | Ticket ("round each part commercially to the cent") | No |
| R3 | Net − Σ shares (positive or negative, possibly several cents) goes entirely to the cost centre with the largest percentage. It is not spread by largest remainder. | Ticket ("put the difference on the cost centre with the largest percentage") | No. The largest-remainder method fails four tests. |
| R4 | "Commercially" means half away from zero, also for negative amounts. | Ticket, standard German usage | Mild. Two tests have shares of exactly half a cent (50.005 and −50.005); banker's rounding fails them. |
| R5 | The VAT is split separately by R2 and R3, with its own difference going to the largest percentage. It is not derived from the net share or from a split of the gross. | Ticket ("Split the VAT shown on the invoice separately, in the same way") | No |
| R6 | A VAT-exempt cost centre's cost = its net share + its VAT share. Any other cost centre's cost = its net share. | Ticket | No |
| R7 | On a tie for the largest percentage, the first of them in the key takes the difference. | Ticket ("the first one in the key, if several share the largest") | No. Two tests hinge on the tie (50/50). |
| R8 | Recoverable VAT = the sum of the VAT shares of the cost centres that are not exempt. Costs + recoverable VAT = net + VAT. | Ticket | No |
| R9 | A credit note (negative net and VAT) is split by the same rules; its shares are negative and an exempt centre's cost goes down by its VAT share. | Ticket ("credit notes come through the same way, with negative amounts") | No |
