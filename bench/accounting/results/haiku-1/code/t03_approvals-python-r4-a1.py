from decimal import Decimal, ROUND_HALF_UP, localcontext


def _eur_amount(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> Decimal:
    if amount <= 0:
        raise ValueError("amount must be positive")
    if currency == "EUR":
        rate = Decimal(1)
    else:
        if currency not in rates:
            raise ValueError(f"no exchange rate for currency {currency}")
        rate = rates[currency]
        if rate <= 0:
            raise ValueError(f"rate for currency {currency} must be positive")
    with localcontext() as ctx:
        ctx.prec = 60
        converted = amount * rate
    return converted.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    eur = _eur_amount(amount, currency, rates)
    if eur < Decimal("500.00"):
        return ["manager"]
    if eur <= Decimal("5000.00"):
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
