# SARFAR grammar (v0.11)

This is the grammar the v0.1 lexer and parser implement. There is one syntax for each construct. Semicolons are not statement terminators. A newline ends a statement, except where this page says a newline is whitespace.

The parser is recursive descent over this grammar. It is not ambiguous on purpose: `:=` is only a binding, `=` is only assignment, and `==` is only comparison.

## Lexical grammar

```ebnf
source       = { token } ;
token        = newline | comment | ident | keyword | int | string
             | operator | delimiter ;

comment      = "//", { any character except newline } ;
newline      = "\n" | "\r" | "\r\n" ;

ident        = ident start, { ident continue } ;
ident start  = "A"…"Z" | "a"…"z" | "_" ;
ident continue = ident start | "0"…"9" ;

keyword      = "main" | "mut" | "if" | "else" | "repeat" | "for" | "in"
             | "while" | "break" | "continue"
             | "return" | "echo" | "clone" | "true" | "false"
             | "int" | "string" | "bool" ;

int          = digit, { digit } ;
digit        = "0"…"9" ;

string       = '"', { string item }, '"' ;
string item  = string char | escape | interpolation ;
string char  = any Unicode scalar except '"', "\", "{", newline ;
escape       = "\", ( "n" | "t" | "r" | "\" | '"' | "{" | "}" ) ;
interpolation = "{", expr, "}" ;

operator     = ":=" | "=" | "==" | "!=" | "<=" | ">=" | "<" | ">"
             | "&&" | "||" | "->" | "+" | "-" | "*" | "/" | "%" | "!" | "&" ;
delimiter    = "(" | ")" | "{" | "}" | "[" | "]" | ":" | "," ;
```

Outside a string, source characters are ASCII. A string may contain any Unicode scalar except a raw newline. Write a newline as `\n`.

Newlines are tokens between statements. They are whitespace inside `()`, inside `[]`, and inside a string interpolation, so an expression may wrap there:

```sfr
echo(
    1 + 2
)
```

A break between a binary operator and its operand is not a continuation. Put the operator's operands on the same line, or wrap the expression in parentheses.

`//` comments run to the end of the line and do not consume the newline.

## Syntactic grammar

```ebnf
program      = { newline }, { item, { newline } } ;
item         = function | main ;
main         = "main", block ;
function     = ident, "(", [ param list ], ")", "->", type, block ;
param list   = param, { ",", param } ;
param        = ident, ":", type ;
type         = "int" | "string" | "bool" | "[", type, "]"
             | "&", [ "mut" ], type ;          (* parameter types only; see below *)

block        = "{", { newline }, [ stmt list ], "}" ;
stmt list    = stmt, { newline, { newline }, stmt }, { newline } ;

stmt         = let | assign | echo | return | if | repeat | for | while
             | break | continue | block | expr ;
let          = [ "mut" ], ident, [ ":", type ], ":=", expr ;
assign       = ident, "=", expr
             | ident, "[", expr, "]", { "[", expr, "]" }, "=", expr ;
echo         = "echo", "(", expr, ")" ;
return       = "return", expr ;
if           = "if", expr, block, [ "else", ( if | block ) ] ;
repeat       = "repeat", expr, block ;
while        = "while", expr, block ;
break        = "break" ;
continue     = "continue" ;
for          = "for", ident, "in", expr, block ;

expr         = or ;
or           = and, { "||", and } ;
and          = equality, { "&&", equality } ;
equality     = relation, { ( "==" | "!=" ), relation } ;
relation     = addition, { ( "<" | "<=" | ">" | ">=" ), addition } ;
addition     = multiplication, { ( "+" | "-" ), multiplication } ;
multiplication = unary, { ( "*" | "/" | "%" ), unary } ;
unary        = ( "-" | "!" ), unary | borrow | postfix ;
borrow       = "&", [ "mut" ], unary ;         (* call arguments and for sources only *)
postfix      = primary, { call | index } ;
call         = "(", [ arg list ], ")" ;
index        = "[", expr, "]" ;
arg list     = expr, { ",", expr } ;
primary      = int | string | "true" | "false" | ident
             | "(", expr, ")" | array
             | "clone", "(", expr, ")" ;
array        = "[", [ arg list ], "]" ;
```

There are no trailing commas. There is no unary `+`. There is no semicolon.

`else if` is `else` followed by another `if`. Newlines between `}` and `else` are allowed.

## Names and bindings

A binding is immutable unless it starts with `mut`.

```sfr
name := "SARFAR"      (* immutable *)
mut count := 1
count = count + 1     (* assignment; only legal for mut *)
```

`:=` always creates a binding. `=` always assigns. They are not interchangeable.

A binding may carry a type:

```sfr
xs: [int] := []
flag: bool := true
```

Without a type, the binding takes the type of its initializer. An empty array has no element type unless the binding declares one.

Names are block-scoped. An inner block may shadow an outer name. Two bindings with the same name in one block are an error. Function parameters are immutable and live in a scope just outside the function body, so the body may shadow a parameter.

Top-level items are functions and exactly one `main` block. Functions may be declared before or after `main`. A function is not a value; call it with parentheses. `main` does not take parameters and does not return a value. `return` is only legal inside a function, and every path through a function must return.

Type rules for this grammar are in `docs/types.md`. The checker is a separate pass from parsing and from execution.

## Borrows

`&` is a separate token from `&&`. Write `&mut x`, with a space, for a mutable borrow. `&&x` is the `&&` operator followed by `x`, not two borrows.

The grammar accepts `&T` in any type position and `&expr` in any unary position, so that a misplaced borrow gets a precise diagnostic instead of a parse error. The type checker then enforces where they may appear:

- `&T` and `&mut T` are only the whole type of a function parameter, return type, or local (`SFR-E0031`).
- `&place` and `&mut place` are only a direct call argument, the source of a `for` loop, the initializer of a local, or the value of `return` in a function that returns a borrow, where a place is a name followed by zero or more indexes, such as `xs`, `xs[i]`, or `grid[r][c]` (`SFR-E0032`).

```sfr
total(xs: &[int]) -> int { ... }
echo(total(&nums))
for x in &nums { ... }
```

The rules for what a borrow allows are in `docs/memory-safety.md`.

## Types and operators

| Type | Values |
| --- | --- |
| `int` | Signed 64-bit integer, from `-9223372036854775808` to `9223372036854775807` |
| `string` | A sequence of Unicode scalars |
| `bool` | `true` or `false` |
| `[T]` | A homogeneous array of `T` |

Precedence, tightest first:

| Operators | Associativity | Result |
| --- | --- | --- |
| unary `-` `!` | — | `int` or `bool` |
| `*` `/` `%` | left | `int` |
| `+` `-` | left | `int` |
| `<` `<=` `>` `>=` | left | `bool` |
| `==` `!=` | left | `bool` |
| `&&` | left | `bool` |
| `||` | left | `bool` |

`&&` and `||` evaluate the right operand only when the left does not decide the result. Comparisons do not chain: `1 < 2 < 3` is parsed as `(1 < 2) < 3` and rejected by the type checker.

Ordered comparison accepts two `int`s or two `string`s. String order is the order of their Unicode scalars. `==` and `!=` accept two values of the same type, including arrays.

Integer division truncates toward zero. The sign of `%` follows the dividend, so `-5 / 2` is `-2` and `-5 % 2` is `-1`. Division by zero, remainder by zero, and any operation that does not fit in `int` are runtime errors. They do not wrap.

## Statements that run

`echo(expr)` writes the value and then a newline. A string is written as its contents. An array is written as `[elem, elem]`, and string elements inside an array are quoted. A call used as a statement runs the call and discards the returned value.

`repeat n { ... }` evaluates `n` once. A negative count is a runtime error and the body does not run. Zero runs the body no times.

`while cond { ... }` (v0.11) evaluates `cond`, a `bool` (`SFR-E0026` otherwise), before every iteration. `break` leaves the innermost `while`, `for`, or `repeat`; `continue` starts its next iteration. Either one outside a loop is `SFR-E0038`, and statements after them in the same block are unreachable (`SFR-E0017`). `while`, `break`, and `continue` are reserved words since v0.11.

`for x in array { ... }` binds `x` as immutable for each element. The array is moved into the loop once, up front. Later uses of that binding are use-after-move (`SFR-E0028`). Write `for x in &array { ... }` to borrow the array instead: it stays usable after the loop, and `x` is a read-only borrow of each element. `x` cannot be assigned. Index assignment is `name[i] = expr`, or nested `name[i][j] = expr` (v0.8), on a `mut` array or a `&mut` borrow. Assigning into a temporary, such as `[[1]][0][0] = 2`, is a syntax error (`SFR-E0005`). Indexes start at 0. A negative index is out of bounds.

`clone(expr)` deep-copies `expr` and does not move it. Move and copy rules are in `docs/memory-safety.md`.

A `block` statement is a bare `{ ... }`. Its bindings, and any loans held by them, end at `}`.

## Built-in functions

A function you declare yourself with one of these names takes precedence over the built-in.

| Call | Result | Notes |
| --- | --- | --- |
| `len(x)` | `int` | Elements of an array, or Unicode scalars of a string. Reads `x`. |
| `contains(xs, v)` | `bool` | Whether some element equals `v`. Reads both. |
| `slice(x, start, end)` | same as `x` | Copy of elements (or scalars) `start..end` of an array or string. Reads `x`. Needs `0 <= start <= end <= len(x)`, else `SFR-E0021` at run time. |
| `push(&mut xs, v)` | `int` | Appends `v` (moving it in) and returns the new length. |
| `pop(&mut xs)` | element type | Removes and returns the last element. An empty array is `SFR-E0037` at run time. |

`push` and `pop` change the array, so they take `&mut xs`, written at the call like any mutable loan, and the borrow rules apply: `push(&mut xs, xs[0])` and `push` inside `for x in &xs` are `SFR-E0035`. Passing `xs` instead of `&mut xs` is `SFR-E0008`, with `&mut xs` as the suggested fix. Wrong argument types are `SFR-E0008`; a wrong argument count is `SFR-E0009`.

## What v0.11 leaves out

The grammar has no stored references, no lifetime annotations, no regions, no capabilities, no decimal type, no packages, and no concurrency. Those are described in `roadmap.md` and are not hidden syntax.
