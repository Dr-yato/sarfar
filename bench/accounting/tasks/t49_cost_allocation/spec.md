# Ticket CO-63: Month-end allocation of the service cost centres

**From:** Controlling

At month end we pass the costs of our service cost centres (canteen, IT, buildings and so on) on to the cost centres that use their services. We do it in steps, the step-down method, and today a spreadsheet does it. Please have the system run the allocation.

The cost of a cost centre for the month is the sum of its postings dated in the period, the first and the last day included. The extract we send also holds postings of the days just before and after the period; leave those out. Postings can be negative (credit notes, corrections, canteen income).

The run lists the service cost centres in the order of the steps, each with the key it is allocated by: `headcount`, `square_metres` or `pcs` (number of PCs), as recorded on each cost centre. In its step a service cost centre passes on everything it has at that point: its own costs plus whatever it received in earlier steps. That amount is spread over the other cost centres in proportion to their figure for the key. A service cost centre whose step is done receives nothing more, so the canteen never gets back any IT costs once it has been allocated; a service cost centre whose step comes later does receive from the earlier ones. A cost centre with none of the key gets nothing.

Round each share commercially to the cent. The shares of one step must add up to exactly what the service cost centre passes on, so put any rounding difference on the receiver with the largest figure for the key (if several share the largest, the one that comes first in the cost centre list).

Reject the run if a posting or a step names a cost centre that is not in the list, or if a service cost centre has nobody left to pass its costs on to because none of the remaining cost centres has any of its key.

Return the run id and the allocation lines, step by step and within a step in the order of the cost centre list: one line for each receiver with a figure above zero, with the service cost centre, the receiver and the amount. Then, for every cost centre in the order of the list: its own costs for the month, what it received, what it passed on, and its final cost (own costs plus received less passed on, which is zero for a service cost centre). All amounts are in EUR.

## Examples
Example 1. Run 2026-03, period 2026-03-01 to 2026-03-31. Cost centres (headcount, square metres, PCs): CANTEEN (3, 80, 1), IT (4, 50, 6), PROD (20, 600, 4), SALES (8, 120, 10). Steps: CANTEEN by headcount, then IT by PCs. Postings: CANTEEN 7,000.00 on 2026-03-31; IT 12,000.00 on 2026-03-15; PROD 50,000.00 on 2026-03-20; SALES 20,000.00 on 2026-03-20.

Step 1: CANTEEN passes on 7,000.00 by headcount to IT, PROD and SALES (4 + 20 + 8 = 32): 875.00, 4,375.00 and 1,750.00. Step 2: IT passes on 12,000.00 + 875.00 = 12,875.00 by PCs to PROD and SALES (4 + 10 = 14; CANTEEN is done): 3,678.57 and 9,196.43. Final costs: CANTEEN 0.00, IT 0.00, PROD 58,053.57, SALES 30,946.43.

Example 2. Run 2026-04, period 2026-04-01 to 2026-04-30. Cost centres (headcount, square metres, PCs): BUILDINGS (1, 20, 1), WORKSHOP (6, 150.5, 2), OFFICE (5, 49.5, 5). Steps: BUILDINGS by square metres. Postings: BUILDINGS 1,500.00 on 2026-04-01 and 900.00 on 2026-04-30.

BUILDINGS passes on 2,400.00 by square metres (150.5 + 49.5 = 200): WORKSHOP 1,806.00 and OFFICE 594.00. Final costs: BUILDINGS 0.00, WORKSHOP 1,806.00, OFFICE 594.00.
