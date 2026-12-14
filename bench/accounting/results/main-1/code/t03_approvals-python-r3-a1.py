from decimal import Decimal, ROUND_HALF_UP


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    amount = Decimal(amount)
    if not amount.is_finite() or amount <= 0:
        raise ValueError("amount must be positive")

    if currency == "EUR":
        rate = Decimal(1)
    else:
        if currency not in rates:
            raise ValueError("missing rate for currency")
        rate = Decimal(str(rates[currency])) if not isinstance(rates[currency], Decimal) else rates[currency]
        if not rate.is_finite() or rate <= 0:
            raise ValueError("rate must be positive")

    eur = (amount * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)

    if eur < Decimal("500.00"):
        return ["manager"]
    if eur <= Decimal("5000.00"):
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
