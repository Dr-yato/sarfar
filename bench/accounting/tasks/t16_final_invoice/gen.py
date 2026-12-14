"""Rows for t16_final_invoice: (why, [rule ids], input). The first two are the public examples.
A deposit invoice is [net, vat, paid]."""
from decimal import Decimal

FIELDS = ["net", "vat", "gross", "deposits_net", "deposits_vat", "remaining_net", "remaining_vat", "received", "amount_due"]


def call(m, inp):
    deps = [m.Deposit(Decimal(n), Decimal(v), Decimal(p)) for n, v, p in inp["deposits"]]
    try:
        r = m.final_invoice(Decimal(inp["contract_net"]), Decimal(inp["vat_pct"]), deps)
    except ValueError:
        return "ERROR"
    return [str(getattr(r, f)) for f in FIELDS]


def fi(contract_net, vat_pct, deposits):
    return {"contract_net": contract_net, "vat_pct": vat_pct, "deposits": deposits}


ROWS = [
 ("public example 1", [], fi("10000.00", "19", [["3000.00", "570.00", "3570.00"], ["4000.00", "760.00", "4760.00"]])),
 ("public example 2", [], fi("5000.00", "19", [["2000.00", "380.00", "1000.00"]])),
 ("two deposits of 3,333.33: remaining VAT is 1,900.00 - 1,266.66 = 633.34 (19% of the remaining net gives 633.33)",
  ["R3", "R4"], fi("10000.00", "19", [["3333.33", "633.33", "3966.66"], ["3333.33", "633.33", "3966.66"]])),
 ("three deposits for a round gross of 2,000.00: remaining VAT 942.01 (19% of the remaining net gives 942.02)",
  ["R3", "R4"], fi("10000.00", "19", [["1680.67", "319.33", "2000.00"]] * 3)),
 ("contract VAT 1,001.50 x 19% = 190.285 rounds to 190.29 (half-even gives 190.28)",
  ["R1", "R4"], fi("1001.50", "19", [["500.00", "95.00", "595.00"]])),
 ("7% contract without deposits: 2,001.50 x 7% = 140.105 rounds to 140.11 (half-even gives 140.10)",
  ["R1"], fi("2001.50", "7", [])),
 ("an unpaid deposit invoice is deducted like the others, and its amount is still due",
  ["R2", "R5"], fi("8000.00", "19", [["2000.00", "380.00", "2380.00"], ["3000.00", "570.00", "0.00"]])),
 ("paid, part-paid and unpaid deposit invoices: amount due is the gross less the 9,950.00 received",
  ["R2", "R5"], fi("24500.00", "19", [["5000.00", "950.00", "5950.00"], ["7500.00", "1425.00", "4000.00"], ["6000.00", "1140.00", "0.00"]])),
 ("deposits add up to exactly the contract net: accepted, remaining net 0.00 and remaining VAT 0.01",
  ["R4", "R7"], fi("10000.00", "19", [["3333.33", "633.33", "3966.66"], ["3333.33", "633.33", "3966.66"], ["3333.34", "633.33", "3966.67"]])),
 ("deposits one cent over the contract net: rejected",
  ["R7"], fi("10000.00", "19", [["5000.00", "950.00", "5950.00"], ["5000.01", "950.00", "5950.01"]])),
 ("reduced contract: the unpaid deposit invoice counts too, so the deposits are over the contract net and it is rejected",
  ["R2", "R7"], fi("6000.00", "19", [["4000.00", "760.00", "4760.00"], ["3000.00", "570.00", "0.00"]])),
 ("rate cut: deposits were invoiced at 19%, the final invoice is at 16%, so the remaining VAT is -220.00",
  ["R3", "R4", "R5"], fi("20000.00", "16", [["8000.00", "1520.00", "9520.00"], ["10000.00", "1900.00", "11900.00"]])),
 ("rate cut: the deposit gross is over the contract gross but its net is not, so no reject; the customer gets 18.10 back",
  ["R4", "R6", "R7"], fi("1000.00", "16", [["990.00", "188.10", "1178.10"]])),
 ("rate rise: deposits were invoiced at 16%, the final invoice is at 19%, so the remaining VAT is 390.00 (not 285.00)",
  ["R3", "R4"], fi("5000.00", "19", [["2000.00", "320.00", "2320.00"], ["1500.00", "240.00", "1740.00"]])),
 ("no deposit invoices: the whole contract is still to pay",
  ["R1", "R5"], fi("1234.56", "19", [])),
 ("four paid deposits of 50.03, each with VAT rounded up to 9.51: remaining VAT -0.02 and a refund of 0.02",
  ["R4", "R6", "R7"], fi("200.12", "19", [["50.03", "9.51", "59.54"]] * 4)),
 ("deposit for a round gross of 4,000.00 shows VAT 638.66 (19% of its net gives 638.65); the second one is part-paid",
  ["R3", "R4", "R5"], fi("12000.00", "19", [["3361.34", "638.66", "4000.00"], ["3361.34", "638.66", "2500.00"]])),
 ("large contract with five deposit invoices, one unpaid and one part-paid",
  ["R1", "R2", "R4", "R5"], fi("1234567.89", "19", [["200000.00", "38000.00", "238000.00"], ["250000.00", "47500.00", "297500.00"],
                                                 ["168067.23", "31932.77", "200000.00"], ["300000.00", "57000.00", "150000.00"],
                                                 ["125000.50", "23750.10", "0.00"]])),
]
