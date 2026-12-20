"""Rows for t13_vat_return. A document is [kind, credit_note, rate, net, vat, deductible]."""
from decimal import Decimal


def d(kind, rate, net, vat="0.00", credit=False, deductible=True):
    return [kind, credit, rate, net, vat, deductible]


def call(m, inp):
    docs = [m.Document(k, c, r, Decimal(n), Decimal(v), dd) for k, c, r, n, v, dd in inp["documents"]]
    v = m.vat_return(docs)
    return [str(x) for x in (v.output_vat_19, v.output_vat_7, v.tax_free_sales, v.acquisition_vat, v.input_vat, v.balance)]


def p(*docs):
    return {"documents": list(docs)}


ROWS = [
 ("public example 1", [], p(d("sale", 19, "1000.00", "190.00"), d("sale", 7, "200.00", "14.00"), d("purchase", 19, "500.00", "95.00"))),
 ("public example 2", [], p(d("sale", 0, "800.00"), d("eu_purchase", 19, "300.00"), d("purchase", 19, "100.00", "19.00"))),
 ("VAT is taken as printed: 9.55 on net 50.15 and 2.34 on net 33.30 (recomputing gives 9.53 and 2.33)", ["R2", "R9"],
  p(d("sale", 19, "50.15", "9.55"), d("purchase", 7, "33.30", "2.34"))),
 ("a sales credit note at 7% reduces output VAT at 7%", ["R1", "R3"],
  p(d("sale", 7, "500.00", "35.00"), d("sale", 7, "100.00", "7.00", credit=True))),
 ("a supplier credit note reduces input VAT (adding it would raise input VAT)", ["R3", "R7", "R9"],
  p(d("sale", 19, "1000.00", "190.00"), d("purchase", 19, "400.00", "76.00"), d("purchase", 19, "50.00", "9.50", credit=True))),
 ("EU purchase VAT on the boundary: 1,233.50 x 19% = 234.365 rounds to 234.37 (banker's rounding gives 234.36)", ["R4", "R5", "R6"],
  p(d("eu_purchase", 19, "1233.50"))),
 ("EU purchase VAT is rounded per document: 3 x 19.00 = 57.00 (rounding the total gives 57.01)", ["R4", "R5"],
  p(d("eu_purchase", 19, "100.02"), d("eu_purchase", 19, "100.02"), d("eu_purchase", 19, "100.02"))),
 ("EU purchase for the exempt rentals: acquisition VAT is still owed, but not deductible", ["R5", "R7", "R9"],
  p(d("sale", 19, "3000.00", "570.00"), d("eu_purchase", 19, "2000.00", deductible=False))),
 ("German purchase for the exempt rentals: its VAT is not input VAT", ["R7"],
  p(d("purchase", 19, "1000.00", "190.00", deductible=False), d("purchase", 19, "200.00", "38.00"))),
 ("a credit note on a non-deductible purchase does not change input VAT", ["R3", "R7"],
  p(d("purchase", 19, "1000.00", "190.00", deductible=False), d("purchase", 19, "100.00", "19.00", credit=True, deductible=False),
    d("purchase", 7, "100.00", "7.00"))),
 ("EU purchase of books at 7%: acquisition VAT, not output VAT at 7%; 249.50 x 7% = 17.465 rounds to 17.47", ["R4", "R5", "R6"],
  p(d("sale", 7, "100.00", "7.00"), d("eu_purchase", 7, "249.50"))),
 ("an EU supplier credit note reverses both acquisition and input VAT, computed per document", ["R3", "R4", "R5"],
  p(d("eu_purchase", 19, "1000.00"), d("eu_purchase", 19, "10.55", credit=True))),
 ("credit note on a non-deductible EU purchase reduces acquisition VAT only", ["R3", "R5", "R7"],
  p(d("eu_purchase", 19, "500.00", deductible=False), d("eu_purchase", 19, "100.00", credit=True, deductible=False))),
 ("exports and EU reverse-charge sales are tax-free sales; a credit note on an export reduces them", ["R3", "R8"],
  p(d("sale", 0, "800.00"), d("sale", 0, "1200.00"), d("sale", 0, "150.00", credit=True), d("sale", 19, "10.00", "1.90"))),
 ("more input VAT than output VAT: the balance is negative (a refund)", ["R9"],
  p(d("purchase", 19, "10000.00", "1900.00"), d("sale", 19, "2000.00", "380.00"))),
 ("credit notes larger than the sales at 19%: output VAT at 19% is negative", ["R1", "R3", "R9"],
  p(d("sale", 19, "500.00", "95.00", credit=True), d("sale", 19, "100.00", "19.00"))),
 ("no documents: every figure is 0.00", ["R9"], p()),
 ("a full month with every kind of document", ["R1", "R2", "R3", "R4", "R5", "R7", "R8", "R9"],
  p(d("sale", 19, "12480.35", "2371.28"), d("sale", 7, "3120.40", "218.42"), d("sale", 19, "480.00", "91.20", credit=True),
    d("sale", 0, "5600.00"), d("purchase", 19, "2310.90", "439.07"), d("purchase", 7, "88.80", "6.22"),
    d("purchase", 19, "740.00", "140.60", deductible=False), d("eu_purchase", 19, "1450.50"),
    d("eu_purchase", 7, "320.15", deductible=False), d("purchase", 19, "120.00", "22.80", credit=True))),
]
