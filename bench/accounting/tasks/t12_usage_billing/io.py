"""How the test program calls this task. sfr_body: the statements of `main`; py_call: one line that sets `r`.
Output, one per line: billable_units, usage_charge, top_up, net, vat, gross."""

FIELDS = ["usage_charge", "top_up", "net", "vat", "gross"]


def sfr_body(inp, dec):
    tiers = ", ".join(f"Tier(up_to: {u}, unit_price: {dec(p)})" for u, p in inp["tiers"])
    out = "".join(f"    echo(amount(r.{f}))\n" for f in FIELDS)
    return (f"    tiers: [Tier] := [{tiers}]\n"
            f'    plan := Plan(kind: "{inp["kind"]}", included_units: {inp["included"]}, tiers: tiers, minimum_charge: money({dec(inp["minimum"])}, "EUR"))\n'
            f'    r := usage_invoice(plan, {inp["used"]})\n'
            "    echo(r.billable_units)\n" + out)


def py_call(inp):
    tiers = ", ".join(f'S.Tier({u}, Decimal("{p}"))' for u, p in inp["tiers"])
    fields = ", ".join(f"v.{f}" for f in FIELDS)
    return (f'v = S.usage_invoice(S.Plan("{inp["kind"]}", {inp["included"]}, [{tiers}], Decimal("{inp["minimum"]}")), {inp["used"]}); '
            f"r = [v.billable_units, {fields}]")
