"""Input rows of t60. Each document is exactly what the solution receives (a str is the text itself).
Expected results come from ref.py; HAND holds results worked out by hand, which parity.py compares with them."""
import json, random
from datetime import date, timedelta


def eur(s):
    return {"amount": s, "currency": "EUR"}


def cost(name, amount, key="Area", capped=False):
    return {"name": name, "amount": eur(amount), "key": key, "capped": capped}


def let(number, flat, moved_in="2024-05-01", moved_out="9999-12-31", persons=1, advances="0.00"):
    return {"number": number, "flat": flat, "moved_in": moved_in, "moved_out": moved_out, "persons": persons, "advances": eur(advances)}


def building(flats, costs, tenancies, caps=(), year=2026):
    return {"year": year, "flats": [{"flat": f, "area": a} for f, a in flats], "costs": list(costs), "tenancies": list(tenancies),
            "caps": [{"tenancy": t, "yearly": eur(a)} for t, a in caps]}


def big(seed, flats, year):
    """A building with moves and empty weeks, always the same for one seed."""
    rng = random.Random(seed)
    homes = [("W%02d" % (i + 1), "%d.%d" % (rng.randrange(28, 120), rng.choice([0, 5, 25, 75]))) for i in range(flats)]
    tenancies, caps = [], []
    for name, _ in homes:
        day = date(year - rng.randrange(1, 6), rng.randrange(1, 13), 1)
        while day <= date(year, 12, 31):
            if rng.random() < 0.55:
                end = date(9999, 12, 31)
            else:
                end = max(day, date(year, 1, 1)) + timedelta(days=rng.randrange(40, 300))
            number = "T-%03d" % (len(tenancies) + 1)
            tenancies.append(let(number, name, day.isoformat(), end.isoformat(), rng.randrange(1, 6), "%d.00" % rng.randrange(200, 2600, 20)))
            if rng.random() < 0.3:
                caps.append((number, "%d.50" % rng.randrange(300, 900)))
            if end.year > year:
                break
            day = end + timedelta(days=rng.choice([1, 1, 15, 31]))
    rng.shuffle(tenancies)
    costs = [cost("Property tax", "7312.44", "Area", False), cost("Cleaning", "4180.75", "Area", True), cost("Garden", "2999.99", "Area", True),
             cost("Water", "5631.08", "Persons", False), cost("Waste", "2417.30", "Persons", True)]
    return building(homes, costs, tenancies, caps, year)


AB = [("A", "60"), ("B", "40")]
FIFTY = [("A", "50"), ("B", "50")]

PUBLIC = [
 ("public example 1", building(AB, [cost("Property tax", "1000.00"), cost("Water", "365.00", "Persons")],
                               [let("T-1", "A", persons=2, advances="500.00"), let("T-2", "B", persons=1, advances="550.00")])),
 ("public example 2", building(FIFTY, [cost("Cleaning", "1200.00", capped=True)], [let("T-1", "A"), let("T-2", "B")], [("T-1", "500.00")])),
 ("public example 3", building(AB, [cost("Property tax", "1000.00")], [let("T-1", "A", moved_out="2026-06-30"), let("T-2", "A", moved_in="2026-06-30")])),
]

BUSINESS = [
 ("flat B is empty from April: the owner bears it (tempting: the other tenant pays 100% of the area that is let)",
  ["R1", "R2"], building(AB, [cost("Property tax", "3650.00")], [let("T-1", "A", advances="2000.00"), let("T-2", "B", moved_out="2026-03-31", advances="600.00")])),
 ("a flat empty all year",
  ["R2"], building([("A", "60"), ("B", "40"), ("C", "25")], [cost("Insurance", "2500.00")], [let("T-1", "A"), let("T-2", "B")])),
 ("water by persons times days: the empty months cost the owner nothing (tempting: persons alone, or the owner pays for the empty flat)",
  ["R1", "R3"], building(AB, [cost("Water", "1000.00", "Persons")], [let("T-1", "A", persons=2), let("T-2", "B", moved_out="2026-03-31", persons=1)])),
 ("a cap for half a year is reduced to the days: 184 of 365 (tempting: the full yearly cap)",
  ["R1", "R5"], building(FIFTY, [cost("Cleaning", "2000.00", capped=True)], [let("T-1", "A"), let("T-2", "B", moved_in="2026-07-01")], [("T-2", "730.00")])),
 ("the cap holds for the capped costs alone (tempting: for everything)",
  ["R5"], building(FIFTY, [cost("Property tax", "800.00"), cost("Cleaning", "900.00", capped=True)], [let("T-1", "A", advances="700.00"), let("T-2", "B")], [("T-1", "500.00")])),
 ("the cap is for the capped costs together, not for each of them",
  ["R5"], building(FIFTY, [cost("Cleaning", "700.00", capped=True), cost("Garden", "500.00", capped=True)], [let("T-1", "A"), let("T-2", "B")], [("T-1", "400.00")])),
 ("what one cap takes off is the owner's and not the other tenant's, also for costs by persons",
  ["R5", "R6"], building(FIFTY, [cost("Waste", "900.00", "Persons", True)], [let("T-1", "A", persons=2), let("T-2", "B", persons=1)], [("T-1", "250.00")])),
 ("a cap that is not reached takes nothing off",
  ["R5"], building(FIFTY, [cost("Cleaning", "900.00", capped=True)], [let("T-1", "A"), let("T-2", "B")], [("T-1", "450.00"), ("T-2", "450.01")])),
 ("a leap year: 60 days of 366 (tempting: 365)",
  ["R1", "R2"], building([("A", "80")], [cost("Property tax", "3660.00")], [let("T-1", "A", moved_out="2024-02-29", moved_in="2023-01-01")], year=2024)),
 ("three equal flats and 100.00: each 33.33, the owner bears 0.01",
  ["R4", "R6"], building([("A", "50"), ("B", "50"), ("C", "50")], [cost("Lift", "100.00")], [let("T-1", "A"), let("T-2", "B"), let("T-3", "C")])),
 ("three equal flats and 200.00: each 66.67, the owner's share is -0.01 (tempting: 0.00, or the last tenant takes the difference)",
  ["R4", "R6"], building([("A", "50"), ("B", "50"), ("C", "50")], [cost("Lift", "200.00")], [let("T-1", "A"), let("T-2", "B"), let("T-3", "C")])),
 ("one flat with two tenants one after the other and no gap: all costs are borne by the two",
  ["R1", "R3"], building([("A", "70.5")], [cost("Property tax", "730.00"), cost("Water", "730.00", "Persons")],
                         [let("T-1", "A", moved_out="2026-05-26", persons=3), let("T-2", "A", moved_in="2026-05-27", persons=2)])),
 ("a tenancy of a single day, 31 December",
  ["R1"], building(FIFTY, [cost("Property tax", "7300.00")], [let("T-1", "A", advances="3650.00"), let("T-2", "B", moved_in="2026-12-31", moved_out="2027-06-30", advances="100.00")])),
 ("the statements keep the order of the tenancies, not of the flats, and a tenancy of an earlier year in the list order of the request",
  ["R1", "R7"], building([("A", "45.5"), ("B", "54.5")], [cost("Insurance", "1000.00")], [let("T-9", "B", moved_in="2019-02-01"), let("T-1", "A", moved_in="2026-10-01"), let("T-5", "A", moved_out="2026-08-31")])),
 ("a capped cost of 0.00 and a cap of 0.00: nothing of the capped costs is charged",
  ["R5"], building(FIFTY, [cost("Garden", "0.00", capped=True), cost("Cleaning", "320.00", capped=True), cost("Water", "100.00", "Persons")], [let("T-1", "A", advances="50.00"), let("T-2", "B", persons=3)], [("T-1", "0.00")])),
 ("half a cent is rounded up: a quarter of 0.10 is 0.025 -> 0.03 (tempting: banker's, 0.02)",
  ["R4", "R6"], building([("A", "30"), ("B", "90")], [cost("Key", "0.10")], [let("T-1", "A"), let("T-2", "B")])),
 ("a building with 12 flats, moves, empty weeks and caps",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7"], big(5, 12, 2026)),
 ("a building with 18 flats in a leap year",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7"], big(21, 18, 2028)),
]

GOOD = building(AB, [cost("Property tax", "1000.00", capped=True), cost("Water", "365.00", "Persons")],
                [let("T-1", "A", persons=2, advances="500.00"), let("T-2", "B", moved_in="2026-04-01", persons=1, advances="450.00")], [("T-1", "560.00")])


def changed(**fields):
    return {**json.loads(json.dumps(GOOD)), **fields}


def without(field):
    return {k: v for k, v in GOOD.items() if k != field}


def second_tenancy(**fields):
    return changed(tenancies=[GOOD["tenancies"][0], {**GOOD["tenancies"][1], **fields}])


TEXT = json.dumps(GOOD, indent=1)

BAD = [
 ("amount as number", "the advances are written as the number 450.00", TEXT.replace('"450.00"', "450.00")),
 ("third decimal", "water costs of 365.125", changed(costs=[GOOD["costs"][0], cost("Water", "365.125", "Persons")])),
 ("unknown field", "a flat with a field `floor`", changed(flats=[{"flat": "A", "area": "60", "floor": "2"}, {"flat": "B", "area": "40"}])),
 ("key twice", "the number of persons is written twice", TEXT.replace('"persons": 2,', '"persons": 2,\n   "persons": 3,')),
 ("other currency", "a cap in CHF", changed(caps=[{"tenancy": "T-1", "yearly": {"amount": "560.00", "currency": "CHF"}}])),
 ("missing field", "a cost that does not say whether it is capped", changed(costs=[{"name": "Water", "amount": eur("365.00"), "key": "Persons"}])),
 ("missing field", "no list of caps", without("caps")),
 ("broken rule", "a tenancy that ended in the year before", second_tenancy(moved_in="2024-01-01", moved_out="2025-12-31")),
 ("broken rule", "a tenancy of a flat that is not in the building", second_tenancy(flat="C")),
 ("broken rule", "two tenancies of one flat overlap for months", second_tenancy(flat="A")),
 ("broken rule", "a tenancy with no person", second_tenancy(persons=0)),
 ("broken rule", "a cap for a tenancy that does not exist", changed(caps=[{"tenancy": "T-7", "yearly": eur("560.00")}])),
 ("broken rule", "an area of 0", changed(flats=[{"flat": "A", "area": "60"}, {"flat": "B", "area": "0"}])),
 ("wrong kind", "the number of persons is 1.5", second_tenancy(persons=1.5)),
 ("wrong kind", "a cost shared by \"Rooms\"", changed(costs=[cost("Heating", "900.00", "Rooms")])),
]

# Worked out by hand from the ticket, before the references were run: for each tenancy
# (days, shares, over the cap, charged, balance); then the owner's share.
HAND = {
 # 60% and 40% of 1000; 365 x 2/3 = 243.33, 365 / 3 = 121.67.
 "public example 1": ([(365, ["600", "243.33"], "0", "843.33", "343.33"), (365, ["400", "121.67"], "0", "521.67", "-28.33")], "0"),
 "public example 2": ([(365, ["600"], "100", "500", "500"), (365, ["600"], "0", "600", "600")], "100"),
 # 10 a day: 6 a day for A = 2190; 4 a day for B x 90 days = 360; empty 275 x 4 = 1100.
 "flat B is empty": ([(365, ["2190"], "0", "2190", "190"), (90, ["360"], "0", "360", "-240")], "1100"),
 # person-days 730 + 90 = 820; 1000 x 730/820 = 890.2439; 1000 x 90/820 = 109.7561.
 "water by persons": ([(365, ["890.24"], "0", "890.24", "890.24"), (90, ["109.76"], "0", "109.76", "109.76")], "0"),
 # July to December = 184 days. 1000 x 184/365 = 504.1096; cap 2 a day = 368; 136.11 over. Owner 2000 - 1000 - 368.
 "a cap for half a year": ([(365, ["1000"], "0", "1000", "1000"), (184, ["504.11"], "136.11", "368", "368")], "632"),
 # 400 + 450; the cap of 500 is above 450: nothing off (on 850 it would take 350).
 "the cap holds for": ([(365, ["400", "450"], "0", "850", "150"), (365, ["400", "450"], "0", "850", "850")], "0"),
 # 10 a day x 60 days = 600.
 "a leap year": ([(60, ["600"], "0", "600", "600")], "3060"),
 "three equal flats and 200.00": ([(365, ["66.67"], "0", "66.67", "66.67")] * 3, "-0.01"),
 # 1 January to 26 May = 31 + 28 + 31 + 30 + 26 = 146 days, 219 left. 2 a day: 292 and 438.
 # Person-days 438 and 438: 365 each.
 "one flat with two tenants": ([(146, ["292", "365"], "0", "657", "657"), (219, ["438", "365"], "0", "803", "803")], "0"),
}


def hand_view(result):
    a = lambda m: m["amount"]
    return ([(s["days"], [a(x) for x in s["shares"]], a(s["over_cap"]), a(s["charged"]), a(s["balance"])) for s in result["statements"]],
            a(result["owner_share"]))
