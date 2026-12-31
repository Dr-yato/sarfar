# Ticket PM-093: Yearly service charge statements of a building

**From:** Property Accounting

Once a year we share the running costs of a building among its tenants, against the advances they paid. Empty flats, moves during the year and capped contracts cause most of the complaints.

You get the year, the flats with their areas, the costs of the year, the tenancies with their first and last day, number of persons and advances for the year, and the yearly caps that some contracts have.

- A tenancy counts for its days within the year, the day of moving in and the day of moving out included. It may have started before the year or go on after it. The year has 365 or 366 days.
- A cost shared by area falls on every square metre of the building, let or empty, for every day of the year. A tenant bears the part for the area of the flat and the days of the tenancy. The part for days on which a flat was empty is the owner's, never the other tenants'.
- A cost shared by persons, such as water, falls only on the people who lived there. A tenant's part is persons times days, out of the persons times days of all tenancies in the year. Empty flats do not count here, and the owner bears nothing for them.
- Each tenant's share of each cost is rounded commercially to the cent.
- A cap limits what a tenant pays for the year of the costs marked as capped; the other costs are charged in full. For a tenancy that covers only part of the year, the yearly cap is reduced to its days out of the days of the year, rounded commercially to the cent. If the shares of the capped costs together exceed the cap, the excess is taken off.
- What a cap takes off is borne by the owner, not by the other tenants. The owner's share is all that the tenants are not charged: empty flats, the excess over the caps, and the cents from rounding, which can even take it a few cents below zero.

A statement shows the days of the tenancy, the share of each cost before the cap, what the cap takes off, the amount charged, the advances, and the balance: charged less advances. Below zero, the tenant gets it back. Statements keep the order of the tenancies. The total costs and the owner's share follow.

## What must be refused

The whole request is refused, without any statement, when

- two tenancies of one flat share a day (the next tenant can move in on the following day at the earliest);
- a tenancy has no day in the year, or ends before it starts;
- a tenancy is of an unknown flat, or a cap of an unknown tenancy;
- a flat or tenancy number occurs twice, or a tenancy has two caps;
- there is no flat, no cost or no tenancy, or the year is not from 2000 to 2100;
- a cost, an advance or a cap is negative, an area is not above zero, or a tenancy has less than one person;
- the data is bad: an amount or a decimal number that is not written as a string (a plain JSON number is refused), an amount finer than a cent, a currency other than EUR, an unknown field, a key written twice, a missing field, or a value of the wrong kind, such as an unknown way of sharing or a day that does not exist.

## Examples
Example 1. Year 2026. Flats A with 60 m² and B with 40 m², both let all year, to T-1 with 2 persons and T-2 with 1. Property tax 1,000.00 by area, water 365.00 by persons. Advances 500.00 and 550.00.
- T-1: 365 days, shares 600.00 and 243.33, charged 843.33, balance 343.33.
- T-2: 365 days, shares 400.00 and 121.67, charged 521.67, balance -28.33.

Total costs 1,365.00, owner's share 0.00.

Example 2. Year 2026. Two flats of 50 m², both let all year. Cleaning 1,200.00 by area, capped. T-1 has a cap of 500.00 a year.

Each share is 600.00. The cap takes 100.00 off for T-1, who is charged 500.00; T-2 is charged 600.00. Owner's share 100.00.

Example 3. T-1 leaves flat A on 2026-06-30 and T-2 moves in on the same day: the request is refused.
