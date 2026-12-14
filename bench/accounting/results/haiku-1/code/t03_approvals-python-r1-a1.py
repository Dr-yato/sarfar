from decimal import Decimal, ROUND_HALF_UP, localcontext


_CENT = Decimal("0.01")
_LIMIT_FINANCE = Decimal("500.00")
_LIMIT_CFO = Decimal("5000.00")


def _to_eur(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> Decimal:
    if currency == "EUR":
        rate = Decimal("1")
    else:
        if currency not in rates:
            raise ValueError(f"no exchange rate for currency {currency!r}")
        rate = rates[currency]
        if rate <= 0:
            raise ValueError(f"exchange rate for {currency!r} must be positive")

    with localcontext() as ctx:
        ctx.prec = 100
        eur = (amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP)
    return eur


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    if amount <= 0:
        raise ValueError("amount must be greater than zero")

    eur_amount = _to_eur(amount, currency, rates)

    if eur_amount < _LIMIT_FINANCE:
        return ["manager"]
    if eur_amount <= _LIMIT_CFO:
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
