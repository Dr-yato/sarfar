# Ticket FA-57: Depreciation schedule for new fixed assets

**From:** Fixed Assets

When we add a fixed asset, we want the system to show its depreciation schedule right away, by fiscal year. Our fiscal year is the calendar year.

We depreciate straight-line over the useful life, down to the residual value. In the year of purchase we depreciate pro rata by month, and the month of purchase counts as a full month: an asset bought in October gets three months in its first year. So unless an asset is bought in January, its schedule runs into one more calendar year than its useful life.

Each year's depreciation is that year's share, by months, of the depreciable amount (cost less residual value), rounded commercially to the cent. We round once for the whole year, not month by month. The final year simply takes whatever is left, so the book value ends exactly at the residual value.

Low-value assets with a cost of up to 800.00 are not depreciated. They are expensed in full in the year of purchase, so their book value at the end of that year is 0.00.

All amounts are in EUR and net of VAT, which we reclaim.

For each year of the schedule, return the year, the depreciation for that year and the book value at the end of the year.

## Examples
Example 1. A machine bought in March 2025 for 12,000.00, no residual value, useful life 5 years.

Result: 2025 depreciation 2,000.00, book value 10,000.00; 2026 2,400.00, 7,600.00; 2027 2,400.00, 5,200.00; 2028 2,400.00, 2,800.00; 2029 2,400.00, 400.00; 2030 400.00, 0.00.

Example 2. A company car bought in January 2024 for 30,000.00, residual value 6,000.00, useful life 6 years.

Result: 2024 to 2029 depreciation 4,000.00 each year; book values 26,000.00, 22,000.00, 18,000.00, 14,000.00, 10,000.00, 6,000.00.
