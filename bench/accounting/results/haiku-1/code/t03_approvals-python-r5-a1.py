from decimal import Decimal, ROUND_HALF_UP, localcontext

_CENT = Decimal("0.01")
_THRESHOLD_FINANCE = Decimal("500.00")
_THRESHOLD_CFO = Decimal("5000.00")


def _eur_rate(currency: str, rates: dict[str, Decimal]) -> Decimal:
    if currency == "EUR":
        return Decimal(1)
    if currency not in rates:
        raise ValueError(f"no exchange rate for currency {currency!r}")
    rate = rates[currency]
    if not isinstance(rate, Decimal) or not rate.is_finite() or rate <= 0:
        raise ValueError(f"invalid exchange rate for currency {currency!r}")
    return rate


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    if not isinstance(amount, Decimal) or not amount.is_finite():
        raise ValueError("amount must be a finite Decimal")
    if amount <= 0:
        raise ValueError("amount must be positive")

    rate = _eur_rate(currency, rates)

    with localcontext() as ctx:
        ctx.prec = 100
        eur_amount = (amount * rate).quantize(_CENT, rounding=ROUND_HALF_UP)

    if eur_amount < _THRESHOLD_FINANCE:
        return ["manager"]
    if eur_amount <= _THRESHOLD_CFO:
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
