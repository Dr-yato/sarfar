from decimal import Decimal, ROUND_HALF_UP, localcontext


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    if amount is None or amount <= 0:
        raise ValueError("amount must be positive")
    if currency == "EUR":
        rate = Decimal(1)
    else:
        if currency not in rates:
            raise ValueError("missing rate for currency")
        rate = rates[currency]
        if rate is None or rate <= 0:
            raise ValueError("rate must be positive")
    with localcontext() as ctx:
        ctx.prec = 100
        eur = (Decimal(amount) * Decimal(rate)).quantize(
            Decimal("0.01"), rounding=ROUND_HALF_UP
        )
    if eur < Decimal("500.00"):
        return ["manager"]
    if eur <= Decimal("5000.00"):
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
