from decimal import Decimal, ROUND_HALF_UP, localcontext

_CENT = Decimal("0.01")
_THRESHOLD_LOW = Decimal("500.00")
_THRESHOLD_HIGH = Decimal("5000.00")


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    if amount <= 0:
        raise ValueError("amount must be greater than zero")

    if currency == "EUR":
        rate = Decimal("1")
    else:
        if currency not in rates:
            raise ValueError(f"no exchange rate for currency {currency!r}")
        rate = rates[currency]
        if rate <= 0:
            raise ValueError(f"exchange rate for currency {currency!r} must be positive")

    with localcontext() as ctx:
        ctx.prec = 50
        eur_amount = (amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP)

    if eur_amount < _THRESHOLD_LOW:
        return ["manager"]
    if eur_amount <= _THRESHOLD_HIGH:
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
