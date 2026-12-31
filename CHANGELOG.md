# Release notes

What a release changes for people who already use SARFAR. Breaking changes come first. What each version added is in [docs/status.md](docs/status.md) and [docs/roadmap.md](docs/roadmap.md).

## Next release (after v0.91.1)

### Breaking: a whole number past 2^53 is refused as an argument

**Who is affected.** Hosts that send an `int` below -9007199254740991 or above 9007199254740991 to an `@entry` function, mostly long identifiers.

**What happens.** The call is refused with `SFR-E0122`, as for amounts below.

**Why.** A binary float does not hold every whole number that large: `9007199254740993` arrives as `9007199254740992`, which is another customer's number and looks like any other.

**What to do.** Declare the identifier as a `string` and send its digits as one, or allow numbers with `--numbers` if the sender keeps every digit.

**Also:** the schemas of arguments have the smaller range. In the OpenAPI description a type with an `int` that is used in arguments and in results has two definitions, `Invoice` and `Invoice_result`, so generated clients get a second type.

**Not affected:** results, `from_json` inside a program, and databases.

### Breaking: an amount sent as a plain JSON number is refused

**Who is affected.** Every program that calls an `@entry` function, through `sarfar call`, `sarfar serve` (HTTP and an agent's tools) or the `sarfar_call` tool of `sarfar mcp`, and sends a `decimal` or the amount of a `money` as a JSON number. Whole numbers such as `"amount": 5` are included.

**What happens.** The call is refused with `SFR-E0122` before any code of the function runs: exit code 5, HTTP status 422, or a tool result with `isError`.

**Why.** Many programs keep a JSON number as a binary float. `90071992547409.93` then arrives as `90071992547409.94`, and nothing can tell that a cent was changed.

**What to do**, one of these:

1. Send strings. This is the better way.

   | Before | After |
   | --- | --- |
   | `{"amount": 19.99, "currency": "EUR"}` | `{"amount": "19.99", "currency": "EUR"}` |
   | `"rate": 0.19` | `"rate": "0.19"` |

2. If the sender keeps every digit (Python with `parse_float=Decimal`, Java's `BigDecimal`), allow numbers with `--numbers` (`"numbers": true` of `sarfar_call`). **Results then have numbers too.** Before this release `--numbers` changed only the results.

**Also:**

- The JSON Schemas and the OpenAPI description now say `string` for these values. Clients generated from the old ones need to be generated again if they send numbers. Under `sarfar serve --numbers`, a type used in both arguments and results has two definitions, `Invoice` and `Invoice_result`.
- In the Rust library, `sarfarc::load_service` and `sarfarc::entry::schema` take one more parameter.

**Not affected:** hosts that send strings, `int` and `float` values, and `from_json` inside a program, which still reads both forms.

More: [docs/calling.md](docs/calling.md#a-decimal-is-a-string-not-a-number).
