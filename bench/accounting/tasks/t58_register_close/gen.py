"""Input rows of t58. Each document is exactly what the solution receives (a str is the text itself).
Expected results come from ref.py; HAND holds results worked out by hand, which parity.py compares with them."""
import json, random


def eur(s):
    return {"amount": s, "currency": "EUR"}


def receipt(number, kind, sales, tip="0.00", voided=False):
    return {"number": number, "kind": kind, "sales": eur(sales), "tip": eur(tip), "voided": voided}


def rows(*parts):
    """Receipts 1001, 1002, ... from (kind, sales[, tip[, voided]])."""
    return [receipt(str(1001 + i), *p) for i, p in enumerate(parts)]


def close(opening, target, limit, receipts, cash, card="0.00", voucher="0.00", out=(), day="2026-05-08", register="K2"):
    return {"register": register, "day": day, "opening_float": eur(opening), "float_target": eur(target),
            "difference_limit": eur(limit), "receipts": receipts, "paid_out": [{"reason": r, "amount": eur(a)} for r, a in out],
            "counted": {"cash": eur(cash), "card": eur(card), "voucher": eur(voucher)}}


def busy_day(seed, n):
    """`n` receipts of a day, always the same ones for one seed."""
    rng, parts = random.Random(seed), []
    for _ in range(n):
        kind = rng.choice(["Cash", "Cash", "Card", "Card", "Card", "Voucher"])
        sales = rng.randrange(180, 9800)
        if rng.random() < 0.1:
            sales = -sales // 3
        tip = rng.choice([0, 0, 50, 100, 137, 250]) if kind != "Voucher" and sales > 0 else 0
        parts.append((kind, "%s%d.%02d" % ("-" if sales < 0 else "", *divmod(abs(sales), 100)), "%d.%02d" % divmod(tip, 100), rng.random() < 0.08))
    return rows(*parts)


PUBLIC = [
 ("public example 1", close("200.00", "200.00", "5.00", rows(("Cash", "23.40", "1.60"), ("Card", "48.90"), ("Voucher", "20.00")), "222.40", "48.90", "20.00")),
 ("public example 2", close("150.00", "160.00", "5.00", rows(("Cash", "12.32"), ("Cash", "7.99"), ("Card", "30.10")), "155.50", "30.10", out=[("flowers", "15.00")])),
 ("public example 3", close("100.00", "100.00", "10.00", rows(("Cash", "60.00")), "148.00")),
]

BUSINESS = [
 ("a tip paid by card is handed out in cash: 6.00 less in the drawer, no difference (tempting: a shortage of 6.00)",
  ["R3", "R4"], close("100.00", "100.00", "10.00", rows(("Cash", "50.00"), ("Card", "80.00", "6.00")), "144.00", "86.00")),
 ("30.00 too much in cash and 30.00 too little by card, limit 10.00: refused (tempting: it adds up to nothing)",
  ["R5"], close("100.00", "100.00", "10.00", rows(("Cash", "50.00"), ("Card", "80.00")), "180.00", "50.00")),
 ("8.00 too much in cash and 8.00 too little by card: both posted, not set off",
  ["R5", "R6"], close("100.00", "100.00", "10.00", rows(("Cash", "50.00"), ("Card", "80.00")), "158.00", "72.00")),
 ("three kinds 6.00 short each, limit 10.00: posted, 18.00 in all (tempting: 18.00 is above the limit)",
  ["R5", "R6"], close("80.00", "80.00", "10.00", rows(("Cash", "50.00"), ("Card", "80.00"), ("Voucher", "25.00")), "124.00", "74.00", "19.00")),
 ("three receipts of 1.02 in cash: 1.00 each (tempting: 3.06 -> 3.05)",
  ["R2"], close("50.00", "50.00", "1.00", rows(("Cash", "1.02"), ("Cash", "1.02"), ("Cash", "1.02")), "53.00")),
 ("sales and tip are rounded together: 9.97 + 1.01 = 10.98 -> 11.00 (tempting: 9.95 + 1.01)",
  ["R2", "R3"], close("50.00", "50.00", "1.00", rows(("Cash", "9.97", "1.01")), "59.99")),
 ("a cash refund of 12.33 pays out 12.35; a card refund stays exact",
  ["R2"], close("120.00", "100.00", "2.00", rows(("Cash", "20.00"), ("Cash", "-12.33"), ("Card", "45.00"), ("Card", "-7.77")), "127.65", "37.23")),
 ("a shortage of exactly the limit is posted",
  ["R5"], close("100.00", "100.00", "5.00", rows(("Cash", "40.00")), "135.00")),
 ("a surplus of one cent above the limit: refused",
  ["R5"], close("100.00", "100.00", "5.00", rows(("Cash", "40.00")), "145.01")),
 ("a voided receipt with a tip counts nowhere",
  ["R1", "R3"], close("100.00", "100.00", "10.00", rows(("Cash", "40.00", "2.00"), ("Cash", "5.00", "1.00", True), ("Card", "9.99", "0.00", True), ("Card", "61.50")), "140.00", "61.50")),
 ("the bank gets what was counted and not what was expected: 149.00 counted, 151.00 expected (tempting: 50.00)",
  ["R7"], close("100.00", "100.00", "5.00", rows(("Cash", "51.00")), "149.00")),
 ("4.99 above the target: no 5-euro note to take",
  ["R7"], close("100.00", "150.00", "5.00", rows(("Cash", "54.99")), "154.99")),
 ("exactly 5.00 above the target: one note",
  ["R7"], close("100.00", "150.00", "5.00", rows(("Cash", "55.00")), "155.00")),
 ("less than the target in the drawer: nothing goes to the bank",
  ["R7"], close("100.00", "250.00", "5.00", rows(("Cash", "30.00"), ("Voucher", "50.00")), "130.00", "0.00", "50.00", [("window cleaner", "0.50")])),
 ("no receipts: the float is counted as it was, a limit of 0.00 allows no difference",
  ["R5", "R7"], close("200.00", "200.00", "0.00", [], "200.00")),
 ("a limit of 0.00 and one cent missing among the vouchers: refused",
  ["R5"], close("200.00", "200.00", "0.00", rows(("Voucher", "15.00")), "200.00", "0.00", "14.99")),
 ("more tips by card than cash in the day: the drawer ends below the float",
  ["R3", "R4", "R7"], close("60.00", "60.00", "3.00", rows(("Card", "140.00", "14.00"), ("Card", "88.40", "8.60"), ("Cash", "12.00")), "49.40", "251.00")),
 ("a day with 22 receipts, voids, refunds and two amounts paid out",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7"], close("250.00", "250.00", "15.00", busy_day(7, 22), "340.17", "447.19", "101.85", [("postage", "8.95"), ("cleaning", "24.50")])),
 ("a day with 30 receipts and small differences in every kind",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7"], close("180.00", "300.00", "20.00", busy_day(11, 30), "781.06", "437.90", "115.23", [("milk", "3.99")])),
]

GOOD = close("100.00", "100.00", "10.00", rows(("Cash", "50.00", "2.00"), ("Card", "80.00", "6.00"), ("Voucher", "15.00")), "144.00", "86.00", "15.00", [("stamps", "1.60")])


def changed(**fields):
    return {**json.loads(json.dumps(GOOD)), **fields}


def without(field):
    return {k: v for k, v in GOOD.items() if k != field}


def first_receipt(**fields):
    return changed(receipts=[{**GOOD["receipts"][0], **fields}] + GOOD["receipts"][1:])


TEXT = json.dumps(GOOD, indent=1)

BAD = [
 ("amount as number", "the cash counted is written as the number 144.00", TEXT.replace('"144.00"', "144.00")),
 ("third decimal", "sales of 50.005", first_receipt(sales=eur("50.005"))),
 ("unknown field", "a receipt with a field `table`", first_receipt(table="12")),
 ("key twice", "the kind of a receipt is written twice", TEXT.replace('"kind": "Cash",', '"kind": "Cash",\n   "kind": "Card",')),
 ("other currency", "a tip in USD", first_receipt(tip={"amount": "2.00", "currency": "USD"})),
 ("missing field", "the vouchers were not counted", changed(counted={"cash": eur("144.00"), "card": eur("86.00")})),
 ("missing field", "no list of amounts paid out", without("paid_out")),
 ("broken rule", "a tip on a voucher receipt", changed(receipts=GOOD["receipts"][:2] + [receipt("1003", "Voucher", "14.00", "1.00")])),
 ("broken rule", "a tip on a refund", first_receipt(sales=eur("-50.00"))),
 ("broken rule", "a negative tip", first_receipt(tip=eur("-2.00"))),
 ("broken rule", "the number of a voided receipt is used again", changed(receipts=GOOD["receipts"] + [receipt("1002", "Card", "80.00", "6.00", True)])),
 ("broken rule", "an amount paid out of -1.60", changed(paid_out=[{"reason": "stamps", "amount": eur("-1.60")}])),
 ("wrong kind", "a receipt paid by \"Cheque\"", first_receipt(kind="Cheque")),
 ("wrong kind", "voided is the text \"false\"", first_receipt(voided="false")),
]

# Worked out by hand from the ticket, before the references were run:
# (expected, difference) for cash, card, voucher; sales, tips, rounding, surplus, shortage, deposit, next float.
HAND = {
 # 200 + 25.00 - 1.60 = 223.40; 222.40 - 223.40 = -1.00; 22.40 above the target: 20.
 "public example 1": ([("223.40", "-1.00"), ("48.90", "0"), ("20.00", "0")], "92.30", "1.60", "0", "0", "1.00", "20.00", "202.40"),
 # 12.30 + 8.00 = 20.30 against 20.31: -0.01. 150 + 20.30 - 15 = 155.30.
 "public example 2": ([("155.30", "0.20"), ("30.10", "0"), ("0", "0")], "50.41", "0", "-0.01", "0.20", "0", "0", "155.50"),
 # 100 + 50 - 6 = 144; terminal 86; 44 above the target: 40.
 "a tip paid by card": ([("144.00", "0"), ("86.00", "0"), ("0", "0")], "130.00", "6.00", "0", "0", "0", "40.00", "104.00"),
 # 150 against 158, 80 against 72; 58 above the target: 55.
 "8.00 too much": ([("150.00", "8.00"), ("80.00", "-8.00"), ("0", "0")], "130.00", "0", "0", "8.00", "8.00", "55.00", "103.00"),
 # 3 x 1.00 = 3.00 against 3.06.
 "three receipts of 1.02": ([("53.00", "0"), ("0", "0"), ("0", "0")], "3.06", "0", "-0.06", "0", "0", "0", "53.00"),
 # 10.98 -> 11.00; 50 + 11.00 - 1.01 = 59.99; 9.99 above the target: 5.
 "sales and tip are rounded together": ([("59.99", "0"), ("0", "0"), ("0", "0")], "9.97", "1.01", "0.02", "0", "0", "5.00", "54.99"),
 # 120 + 20 - 12.35 = 127.65; 7.67 - ... exact sum 7.67, taken 7.65: -0.02. Card 45 - 7.77 = 37.23. 27.65: 25.
 "a cash refund": ([("127.65", "0"), ("37.23", "0"), ("0", "0")], "44.90", "0", "-0.02", "0", "0", "25.00", "102.65"),
 # 60 + 12 - 22.60 = 49.40; terminal 154 + 97 = 251.
 "more tips by card": ([("49.40", "0"), ("251.00", "0"), ("0", "0")], "240.40", "22.60", "0", "0", "0", "0", "49.40"),
}


def hand_view(result):
    a = lambda m: m["amount"]
    return ([(a(k["expected"]), a(k["difference"])) for k in result["kinds"]],
            *(a(result[f]) for f in ("sales", "tips", "cash_rounding", "surplus", "shortage", "deposit", "next_float")))
