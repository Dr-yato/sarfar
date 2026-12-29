# Approval by a person (v0.87)

A program can say "this step needs a person's yes" and name the facts the person decides on. The run then ends at that step, a person reads the question and answers it with a key, and a new run goes past the step: for exactly those facts, and one time. Neither the program nor the one who asks for the run can give the answer, as long as they cannot read the key.

[`examples/approval.sfr`](../examples/approval.sfr) pays by itself up to EUR 500 and asks above that:

```sfr
@entry
pay(payment: Payment) -> Order
    requires payment.amount > money(0d, "EUR")
{
    if payment.amount > money(LIMIT, "EUR") {
        require_approval("Pay {payment.amount} to {payment.vendor}, IBAN {payment.iban}?", payment.invoice)
    }
    return Order(iban: payment.iban, amount: payment.amount, reference: payment.invoice)
}
```

**1. The run ends at the step**, with exit code 7:

```console
$ sarfar call examples/approval.sfr pay --args-file large-payment.json; echo "exit code $?"
error[SFR-E0128]: stopped for the approval of a person: "Pay EUR 1250.00 to Nordlicht GmbH, IBAN DE02120300000000202051?": nobody has approved it yet
  --> examples/approval.sfr:25:9
   |
25 |         require_approval("Pay {payment.amount} to {payment.vendor}, IBAN {payment.iban}?", payment.invoice)
   |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Start it with `--approvals DIR --approval-key-file KEY`: the question goes into DIR, and a person who holds the key answers it with `sarfar approve` (docs/approvals.md).
   = docs: docs/diagnostics.md#sfr-e0128
exit code 7
```

**2. A person answers.** The program is started with a directory and a key (`--approvals DIR --approval-key-file KEY`), so the question is a file in that directory. `sarfar approve` shows it, asks, and writes the answer next to it (here with `--yes`, which does not ask):

```console
$ head -c 32 /dev/urandom > approval.key; sarfar call examples/approval.sfr pay --args-file large-payment.json --approvals asked --approval-key-file approval.key 2>/dev/null; sarfar approve asked/*.request.json --key-file approval.key --by ann --yes | sed 's/until.*/until TIME, for one time/'
A program asks for an approval.

  a call of the entry "pay", arguments sha256:
    "f73436ab185d504fa49ce37821f1229158ab3cb6e0e7895f806c357c76c22a03"
  of "approval.sfr", sha256:
    "7611e1dc140bfb0b6e0784612563a3dae7acdeea7827447456f101be75a226c0"
  asked in "pay" at "approval.sfr", line 25, column 9,
  as question 1 of the run

  value "payment.amount":
    {"amount":"1250.00","currency":"EUR"}
  value "payment.vendor":
    "Nordlicht GmbH"
  value "payment.iban":
    "DE02120300000000202051"
  value "payment.invoice":
    "R-1042"

  the question:
    "Pay EUR 1250.00 to Nordlicht GmbH, IBAN DE02120300000000202051?"

  digest:
    6bbb5e656c72b32cc4bd6faab086a2f639ecedb729a9c2ac7d5d6231d16ceada
approved by "ann" until TIME, for one time
```

**3. The program is started again**, in the same way, and goes on. The next time it asks again:

```console
$ head -c 32 /dev/urandom > key; PAY="sarfar call examples/approval.sfr pay --args-file large-payment.json --approvals asked --approval-key-file key"; $PAY 2>/dev/null; sarfar approve asked/*.request.json --key-file key --by ann --yes >/dev/null; $PAY; $PAY 2>/dev/null; echo "exit code $?"
{"iban":"DE02120300000000202051","amount":{"amount":"1250.00","currency":"EUR"},"reference":"R-1042"}
exit code 7
```

## The call

`require_approval(text, values...)` returns nothing, and it returns only after a yes. Every other end is the end of the run, so there is no result that a program could forget to look at.

- **The text is a literal**, with the values in it: `"Pay {total} to {vendor}?"`. So a reviewer reads in the source what a person will be asked, and `sarfar check --strict` lists every such text. It has at most 500 characters when it is asked.
- **Every value is a name or a field of one**: `total`, `payment.vendor`. Anything else, such as `{len(rows)}`, is bound to a name first (`SFR-E0130`). The request lists each value once more, apart from the text, under this name and as `to_json` writes it, so a vendor who is called `Ann, EUR 1 only` cannot pass for the words around the name.
- **Values that the text does not show** can follow it, up to 32: a list of lines, a reference. They are of a type that JSON carries (`SFR-E0114`) and hold no secret (`SFR-E0117`): bind `shown := mask(iban, 4)` and ask with that. The whole request has at most 64 KiB.
- **It can stand anywhere but in a contract** (`SFR-E0106`) and cannot be passed as a value: in a loop, a closure, a transaction.

## What a yes is for

The request holds, and the answer names by a SHA-256 of all of it:

| Part | So that |
| --- | --- |
| the text and every value | another amount or another vendor is another question |
| the SHA-256 of every file of the program, imports included | a program that was changed after the yes, in a comment even, asks again |
| the entry and the SHA-256 of its arguments, or for `sarfar run` that of the program's arguments | a yes for one call is none for another |
| the file, the line, the column, and the function of the call | a yes to one step is none for another that asks in the same words |
| which question of the run it is, 1, 2, ... | the same words twice in a loop are two questions |

The run makes the request again from what it computes and compares the hash. It never reads the request that was written, so changing that file changes nothing but what a person is shown, and a yes to that is for a run that does not exist.

**A yes is for one time.** Before the program goes on, SARFAR creates a file in the directory that is named after the answer. Creating it fails when it is there, so of any number of runs, also at the same time, one goes on. A run that fails after the step has used its yes up; the person is asked again, and `sarfar approve` says that the same question was approved and used before. The mark is on the disk before the program goes on, so a power cut loses a yes and gives none back.

**It holds for an hour** unless `--valid-for` says otherwise (`30m`, `8h`, at most `30d`). A no holds as long, or until the person answers otherwise: the last answer counts.

## What is not in it

A yes says nothing about what the program does after the step: that is what a review is for, and the hashes bind the yes to the program that was reviewed. Compare them once (`sha256sum pay.sfr`).

The facts are in the request; the world is not. A file, a database, or standard input can have changed between the question and the next run. If the decision rests on something, it belongs into the text or the values: a changed value asks again. The grants are not in it either, such as which server the database `shop` is, and nor is the version of `sarfar`.

## What is done before the step, and twice

The run ends at the step, and the next one starts from the beginning. So:

- **What was done before the step is done, and is done again.** Files, output, and committed transactions stay. The message of `SFR-E0128` counts the files and the transactions.
- **An open transaction is rolled back.** So the best place for the question is inside `db_transaction`, after the statements whose numbers it names and before the end: nothing is kept without the yes, and the numbers are the true ones.

```sfr
return db_transaction("shop", fn() -> Result[int, string] {
    n := db_execute("shop", "delete from orders where year < $1", year)?
    require_approval("Delete {n} orders from before {year}?")
    return Result.Ok(value: n)
})
```

- **Ask once in a run, before the first thing that lasts.** With two questions, the run that stops at the second has used the yes to the first, and the run after it asks the first again, rightly: it does the first step again. For a list of payments ask one question with the total and the list, or make each payment a call of its own.

## Who holds the key

The answer carries an HMAC-SHA-256 with the key, so **whoever can check an answer can also make one**. The process that runs the program holds the key; the program and the one who asks for the run must not.

| Who starts it | Who holds the key | What it is worth |
| --- | --- | --- |
| `sarfar serve`, started by a person or a service of its own user | that user | The clients, agents among them, can ask and cannot approve. The program is the one the server was started with. This is the setup to use. |
| `sarfar run` or `call`, started by a person or a scheduled job | that user | The same against the program. |
| `sarfar mcp`, started by a person, called by an agent | the user of the server | No tool can name, read, or make an approval. But the agent sends the program, and can send one that does not ask; and an agent that also has a shell of the same user can read the key. Use it to develop, and to show a person the question. |
| `sarfar run`, started by an agent in its own shell | nobody can keep it from the agent | Nothing. It can use a key of its own, or a program that does not ask. |

The last line is not a weakness of the key: whoever can start any program with the password of the database, or with the credentials of the bank, needs no approval to use them. **Keep those where the key is**: with a server the agent can call and not control. A signature with a public key would let a server check without being able to approve, and would change nothing about that; it is left out ("What v0.87 leaves out").

Within the process, the key's file, every file that holds the same bytes, and the whole directory are out of the program's reach, whatever it was granted, also for `import` and `--audit`. The key is on no command line and in no message, log, or report. Give the key and the directory to one user: `chmod 600`, and SARFAR makes a directory that is not there with `700`.

**Who can write into the directory** cannot make a yes, but can delete the mark of a used one, or put a yes back that was replaced by a no, and so repeat a yes until its time is over. **Who can set the clock** of the machine can lengthen it. An answer from more than five minutes ahead of the machine's clock counts for nothing.

## `sarfar approve`

`sarfar approve REQUEST --key-file KEY` reads the request and nothing else: no program, no database.

| Option | Meaning |
| --- | --- |
| `--by NAME` | Who answers, for the message and the log. By default the name of the system's user. It is what the holder of the key says, and is not checked. |
| `--valid-for TIME` | `30m`, `8h`, `2d`; `1h` by default. |
| `--deny`, `--reason TEXT` | Say no without being asked, and why. The program's report has the reason, so an agent can act on it. |
| `--yes` | Say yes without being asked, for a program that asks the person in its own way. |

Without `--yes` and `--deny` it asks on the terminal, and only `yes` and `no` are answers. Where standard input or standard output is no terminal it does nothing (exit code 2). Exit codes: 0 answered, 1 not answered, 3 a file cannot be read or is no request.

**What it shows is all there is**, and in a form that nothing in it can disturb. Every text is shown as JSON writes it, in quotes, and each character that a terminal obeys or a reader does not see is written as `\u` and its number: control characters, line breaks, marks that turn the direction of writing, spaces of other widths, the fourth space in a row and each after it. No line has more than 78 columns, and each line of a value starts with four spaces, so in a terminal of 80 columns or more no value can put words where the lines of `sarfar` stand. Letters outside ASCII are shown and listed below with their numbers, because a Cyrillic `а` looks like a Latin `a`; below letters that are written from right to left it says that a terminal can show the digits next to them in another order. A request that is not byte for byte as a run writes it, one with a field more or words in the place of a hash for example, is refused.

The request may be answered on another machine: send the file, answer it there with the key, and put the answer (`DIGEST.answer.json`) into the directory. The report of a run has the request too, as `approval.request`, a text to be saved as it is.

## In reports, servers, and tools

| | Nobody has said yes | A person said no |
| --- | --- | --- |
| Diagnostic | `SFR-E0128` | `SFR-E0129` |
| Exit code of `run` and `call` | 7 | 8 |
| `status` of a call | `needs_approval` | `denied` |
| `sarfar serve` | 409 | 403 |

The report has `approval` with the `digest` and the `request`. An expired, a used, or a forged answer is as good as none: the message says which it was.

- **`sarfar serve`** takes the two flags when it starts. A client that gets a 409 makes the same call again once the person has answered; it sends no approval, since it could not have made one. With `--private-errors` it gets the digest without the question; a client that has the program and can guess the values can check its guess against the digest. Every client that may call can put questions of up to 64 KiB into the directory.
- **`sarfar mcp`** takes the two flags when it starts, and no argument of a tool stands for them.
- **`sarfar test`** takes neither: see below.
- **The audit log** has a record `approval` for every question, `approved`, `requested`, `denied`, `expired`, `used`, or `invalid`, with the digest, who answered, and until when, and no text or value ([audit.md](audit.md)). An approved step is in the log before it is done, and under `--strict` a log that is full stops the program there.
- **The directory** keeps `DIGEST.request.json`, `DIGEST.answer.json`, and `MARK.used`. Nothing is removed by itself; a file that ends in `.tmp` is of a process that was stopped while it wrote. A mark can go when the time of its answer is over, a request at any time.

## Tests

A test says what the person answers, in the `test` block itself, before the call:

```sfr
test "a large one is made after a yes to exactly this payment" {
    expect_approved("Pay EUR 1250.00 to Nordlicht GmbH, IBAN DE02120300000000202051?")
    order := pay(example(money(1250d, "EUR")))
    assert_eq(order.amount, money(1250d, "EUR"))
}

test "and not after a no" {
    expect_denied("Pay EUR 1250.00 to Nordlicht GmbH, IBAN DE02120300000000202051?")
    pay(example(money(1250d, "EUR")))
}
```

The text is the one the person would read, so the test also says that the right question is asked. The answers are for the questions in their order. A test ends, and has passed, at a no it expected; a question it does not answer, another text, and an answer nothing asked for fail it. Outside a `test` block the two are `SFR-E0130`: a program cannot answer itself.

**A test does the step.** After the yes it expects, a test goes on for real, with whatever `sarfar test` was granted, and no person was asked: with `--allow-write` it writes the file. What it does to a database is rolled back when it ends (v0.92, [databases.md](databases.md), "Tests"), but what the database's own functions do outside of a transaction is not. So give tests a directory and a database of their own, and read the `test` blocks of a program that somebody else wrote before you run them with a grant, as you would read its `main`.

## For an AI model: the approval card

This is the text a model writing SARFAR is given, in the style of the language card.

```text
## Approval by a person: require_approval

    delete_old(year: int) -> Result[int, string] {
        return db_transaction("shop", fn() -> Result[int, string] {
            n := db_execute("shop", "delete from orders where year < $1", year)?
            require_approval("Delete {n} orders from before {year}?")   // goes on only after a yes
            return Result.Ok(value: n)
        })
    }

    test "it asks" {
        expect_approved("Delete 3 orders from before 2020?")            // or expect_denied(...)
        ...
    }

- Call it before a payment, a deletion, or any other step that cannot be taken back. It returns nothing; without a person's yes the run ends there (`SFR-E0128`, exit code 7), and nothing after it is done.
- The text is a string literal. In `{...}`, and after the text, only names and fields: `{total}`, `{p.vendor}`; bind anything else first. No secrets: `shown := mask(iban, 4)`.
- Put everything the person decides on into the text or behind it: amount, currency, receiver, count.
- What the run did before the call is done again by the next run. So ask before the first lasting step, or inside `db_transaction`, and once in a run.
- You cannot approve. When a run ends with `SFR-E0128`, show the person `approval.request` from the report, wait, and start the same program again with the same arguments. After `SFR-E0129`, a no, change what the reason names; do not ask the same again.
```

## What v0.87 leaves out

- **Signatures.** With a public key a server could check answers and make none. It needs elliptic curves or hash-based signatures of our own, or a dependency.
- **Approval that the operator demands**, for a doorway the program does not ask at (`--require-approval db_write`). It would have to hold back the statement with its values until the commit, and is a feature of its own. Until then the review shows whether a program asks.
- **More than one person**, roles, and an amount up to which someone may say yes.
- **Waiting.** A run ends and is started again; nothing is kept in memory, and nobody is notified.
- **Going on after the step** instead of from the beginning, and an answer that comes with the next request.
