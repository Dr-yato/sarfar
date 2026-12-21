# Ticket INV-29: Landed costs of import shipments

**From:** Inventory Accounting

When an import container arrives, the goods receipt only carries the purchase prices. The freight, the insurance, the customs duty and the rest come on separate invoices, and today we spread them over the receipt lines in a spreadsheet to get the stock value. Please have the system work out the landed cost of each receipt line.

Each kind of charge is spread over the lines on its own basis:

- `freight` by the weight of the line (the receipt gives the gross weight of the whole line in kg);
- `insurance` and `customs_duty` by the value of the line's goods (quantity × unit price);
- `handling` (unloading and labelling, charged per piece) by the line's quantity;
- storage at the port terminal by weight, like freight, but as a kind of its own: it is not added to the freight.

A shipment can have several invoices of one kind, for example sea freight and the truck from the port, or a credit note from the forwarder. Add up all the charges of a kind first and spread each kind's total once. A charge of any other kind means someone keyed it wrongly: reject the receipt.

Storage is not invoiced separately; we work it out from the receipt. The terminal gives a number of free days and charges the daily fee for every day after them. The day the container arrived and the day we picked it up both count as days at the terminal: a container that arrives on the 3rd and is picked up on the 5th was there 3 days.

Every cent must land on a line, and the shares of a kind must add up to exactly its total. For each kind, work out each line's share exactly, cut it down to whole cents, and then give the cents still missing, one each, to the lines that lost the most in the cutting (on a tie, the line higher up on the receipt). A free sample has no value and so gets no insurance or duty, but it still carries its share of freight, storage and handling.

The landed cost of a line is its goods value plus its shares of all charges. Our stock system keeps the unit cost to four decimal places: the landed cost divided by the quantity, rounded commercially.

Return the receipt number, the storage charge, and for each line in the order of the receipt: the item, the quantity, the goods value, the charges on it (all kinds together), the landed cost and the landed unit cost. Then the total of all charges and the total landed cost. All amounts are in EUR.

## Examples
Example 1. Receipt GR-26-0412. Container arrived 2026-04-06, picked up 2026-04-08, 5 free days, storage 45.00 per day. Lines: LAMP-01, 200 × 12.00, 400 kg; SHADE-07, 500 × 3.00, 100 kg. Charges: freight 1,000.00; insurance 39.00; customs duty 195.00.

Storage: 3 days at the terminal, all free, so 0.00. Freight by weight (400 : 100): 800.00 and 200.00. Goods values 2,400.00 and 1,500.00, so insurance by value: 24.00 and 15.00, and duty: 120.00 and 75.00. LAMP-01: charges 944.00, landed cost 3,344.00, unit cost 3,344.00 / 200 = 16.7200. SHADE-07: charges 290.00, landed cost 1,790.00, unit cost 3.5800. Total charges 1,234.00, total landed cost 5,134.00.

Example 2. Receipt GR-26-0533. Container arrived 2026-05-11, picked up 2026-05-20, 7 free days, storage 60.00 per day. Lines: CHAIR-3, 30 × 40.00, 300 kg; TABLE-9, 10 × 90.00, 500 kg. Charges: freight 600.00; handling 80.00.

Storage: 10 days at the terminal, 3 of them charged: 180.00. Freight by weight (300 : 500): 225.00 and 375.00. Storage by weight: 67.50 and 112.50. Handling by quantity (30 : 10): 60.00 and 20.00. CHAIR-3: goods 1,200.00, charges 352.50, landed cost 1,552.50, unit cost 51.7500. TABLE-9: goods 900.00, charges 507.50, landed cost 1,407.50, unit cost 140.7500. Total charges 860.00, total landed cost 2,960.00.
