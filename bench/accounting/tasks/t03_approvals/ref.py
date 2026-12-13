from decimal import Decimal, ROUND_HALF_UP


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    if amount <= 0:
        raise ValueError("amount must be positive")
    if currency == "EUR":
        rate = Decimal(1)
    elif currency in rates:
        rate = rates[currency]
    else:
        raise ValueError(f"no rate for {currency}")
    if rate <= 0:
        raise ValueError("rate must be positive")
    eur = (amount * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
    if eur < Decimal("500.00"):
        return ["manager"]
    if eur <= Decimal("5000.00"):
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
