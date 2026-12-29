# SARFAR grammar (v0.79)

This is the grammar the v0.1 lexer and parser implement. There is one syntax for each construct. Semicolons are not statement terminators. A newline ends a statement, except where this page says a newline is whitespace.

The parser is recursive descent over this grammar. It is not ambiguous on purpose: `:=` is only a binding, `=` is only assignment, and `==` is only comparison.

## Lexical grammar

```ebnf
source       = { token } ;
token        = newline | comment | ident | keyword | int | float | decimal | string
             | operator | delimiter ;      (* "?" is an operator since v0.17 *)

comment      = "//", { any character except newline } ;
newline      = "\n" | "\r" | "\r\n" ;

ident        = ident start, { ident continue } ;   (* at most 255 bytes, v0.79 *)
ident start  = "A"…"Z" | "a"…"z" | "_" ;
ident continue = ident start | "0"…"9" ;

keyword      = "main" | "mut" | "if" | "else" | "repeat" | "for" | "in"
             | "while" | "break" | "continue" | "struct" | "enum" | "match" | "impl" | "trait" | "import" | "fn" | "const"
             | "return" | "echo" | "clone" | "true" | "false"
             | "int" | "float" | "decimal" | "string" | "bool" ;

int          = digit, { digit } ;
float        = digit, { digit },                         (* v0.26 *)
               ( ".", digit, { digit }, [ exponent ] | exponent ) ;
exponent     = ( "e" | "E" ), [ "+" | "-" ], digit, { digit } ;
decimal      = digit, { digit }, [ ".", digit, { digit } ], "d" ;   (* v0.30; at most 18 places *)
digit        = "0"…"9" ;

string       = '"', { string item }, '"' | lines ;
lines        = '"""', newline, { string item | '"' | newline }, '"""' ;   (* v0.92: see below *)
string item  = string char | escape | interpolation ;
string char  = any Unicode scalar except '"', "\", "{", newline ;
escape       = "\", ( "n" | "t" | "r" | "\" | '"' | "{" | "}" ) ;
interpolation = "{", expr, "}" ;

operator     = ":=" | "=" | "==" | "!=" | "<=" | ">=" | "<" | ">" | ".." | "..="
             | "&&" | "||" | "->" | "+" | "-" | "*" | "/" | "%" | "!" | "&"
             | "|" | "@" ;           (* patterns, v0.42; `@allow`, v0.52 *)
delimiter    = "(" | ")" | "{" | "}" | "[" | "]" | ":" | "," | "." ;
```

Outside a string, source characters are ASCII. A string may contain any Unicode scalar except a raw newline. Write a newline as `\n`.

**Texts over several lines (v0.92).** Between `"""` a text has as many lines as it needs, which is meant for SQL that a person has to read:

```sfr
due := db_query("books", """
    select number, open_amount, open_currency
    from balances
    where due < $1
    order by due
    """, day)?
```

- The text begins on the line after the first `"""` (`SFR-E0138`).
- The indentation that all its lines have is not part of it, so the text above begins with `select`. The line with the last `"""` counts when that stands alone, so lines that are indented more than it keep the difference. A line of spaces alone is an empty line and does not count.
- The line break before a last `"""` that stands alone is not part of it either. An empty line before it is.
- `{...}` and the escapes are those of every string. A `"` stands for itself; three in a row are written `\"\"\"`.
- It is a string like any other, and may stand wherever an expression or a literal pattern may. The path of an `import`, the name of a `test`, and what `@allow` names stay on one line.

The formatter writes the lines one level in from the statement they belong to, and changes no text.

Newlines are tokens between statements. They are whitespace inside `()`, inside `[]`, and inside a string interpolation, so an expression may wrap there:

```sfr
echo(
    1 + 2
)
```

A block opened inside such a group, which only an `if` or `match` used as a value can do (v0.22), is the exception: from its `{` to its `}` newlines separate statements as usual, and after the `}` they are whitespace again. A `{` opens a block when it follows something that ends an expression (a name, a literal, `)`, `]`, `?`, a type, `else`, or `main`); anywhere else it opens a map literal, whose newlines stay whitespace.

A break between a binary operator and its operand is not a continuation. Put the operator's operands on the same line, or wrap the expression in parentheses.

`//` comments run to the end of the line and do not consume the newline. One that begins with exactly three slashes and stands above a declaration is its doc comment (v0.94, [below](#doc-comments)); to the grammar it is a comment like any other.

A name is at most 255 bytes long (v0.79): a longer one is `SFR-E0005`. Every use of a name hashes or copies it while the program runs, so its length must not be the program's to choose.

`\n`, `\r\n`, and a lone `\r` each end a line. Every line number counts them that way: in diagnostics and their snippets, in the formatter, and in the language server, whose positions follow LSP, which counts lines the same way (fixed for a lone `\r` in v0.47).

## Syntactic grammar

```ebnf
program      = { newline }, { item, { newline } } ;
item         = [ "pub" ], ( function | struct | enum | trait | const )   (* "pub": v0.53 *)
             | entry, { newline }, [ "pub" ], function           (* v0.78 *)
             | main | impl | import | test | allow ;
entry        = "@", "entry" ;                         (* a host may call the function: calling.md *)
allow        = "@", "allow", "(", capability, [ ":", string ], ")" ;   (* a plain string, v0.52 *)
capability   = "read" | "write" ;                       (* plain names, not keywords *)
const        = "const", ident, [ ":", type ], ":=", expr ;   (* a constant expression, v0.36 *)
import       = [ "pub" ], "import", string, [ "as", ident ], [ "(", import_name, { ",", import_name }, [ "," ], ")" ] ;
                                                     (* a plain string, v0.20; alias: v0.53; "dep:path", v0.59; list and pub: v0.60 *)
import_name  = ident, [ "as", ident ] ;              (* v0.60 *)
path         = ident, [ ".", ident ] ;                  (* `alias.Name`, v0.53 *)
test         = "test", string, block ;                  (* a plain, non-empty string, v0.24 *)
trait        = "trait", ident, "{", { newline }, { signature, { newline } }, "}" ;   (* v0.23 *)
signature    = ident, "(", [ param list ], ")", [ "->", type ], { contract }, [ { newline }, block ] ;
                                                     (* a block: default, v0.29; no "->": returns nothing, v0.72; contract and the newline before the block: v0.74 *)
impl         = "impl", [ path, "for" ], impl type, "{", { newline }, { function, { newline } }, "}" ;
impl type    = path | "int" | "float" | "string" | "bool" ;   (* built-in types: trait impls only, v0.29; `money` is an ident, v0.46 *)
main         = "main", block ;
struct       = "struct", ident, [ type params ], "{", { newline },
               field decl, { { newline }, ",", { newline }, field decl },
               { newline, { newline }, invariant },              (* v0.74 *)
               { newline }, "}" ;
invariant    = "invariant", expr ;                   (* a plain name; a field `invariant: type` is still a field *)
field decl   = ident, ":", type, [ ":=", expr ] ;   (* a default, struct fields only: v0.41 *)
enum         = "enum", ident, [ type params ], "{", { newline },
               variant, { { newline }, ",", { newline }, variant },
               { newline }, "}" ;
variant      = ident, [ "(", field decl, { ",", field decl }, ")" ] ;
function     = ident, [ type params ], "(", [ param list ], ")", [ "->", type ],
               ( block | contract, { contract }, { newline }, block ) ;   (* no "->": returns nothing, v0.72; contract: v0.74 *)
contract     = { newline }, ( "requires" | "ensures" ), expr ;   (* plain names, not keywords, v0.74 *)
type params  = "[", type param, { ",", type param }, "]" ;          (* v0.16 *)
type param   = ident, [ ":", path, { "+", path } ] ;                 (* a bound: functions only, v0.23 *)
param list   = param, { ",", param } ;
param        = ident, ":", type ;
type         = "int" | "float" | "decimal" | "string" | "bool" | "[", type, "]"
             | "&", [ "mut" ], type           (* parameter types only; see below *)
             | "fn", "(", [ type, { ",", type } ], ")", "->", type   (* v0.25 *)
             | "(", type, ",", type, { ",", type }, ")"             (* tuple, v0.32 *)
             | path, [ "[", type, { ",", type }, "]" ]   (* a struct, enum, or type parameter; `Map`, `money` (v0.46), and `range` (v0.58) *)
             | "money", "[", ident, "]"                  (* v0.75: the ident is a currency code of the table, `money[EUR]` *)
             | "dyn", path, { "+", path } ;              (* a trait object, v0.56; `dyn` is an ident *)

block        = "{", { newline }, [ stmt list ], "}" ;
stmt list    = stmt, { newline, { newline }, stmt }, { newline } ;

stmt         = let | assign | echo | return | if | repeat | for | while
             | break | continue | match | block | expr ;
match        = "match", expr, "{", { newline },
               { arm, { newline } }, [ "else", block, { newline } ], "}" ;
arm          = pattern, [ "if", expr ], block ;               (* guard: v0.27 *)
pattern      = [ ident, "@" ], alternative, { "|", alternative } ;   (* "@", "|": v0.42; ident is not "_" *)
alternative  = ident, [ "(", [ binding, { ",", binding } ], ")" ]
             | literal | range pattern                       (* range: v0.42 *)
             | tuple pattern | "_" ;                         (* v0.37 *)
literal      = [ "-" ], int | string | "true" | "false" ;    (* literals: v0.27 *)
range pattern = bound, ( "..", [ bound ] | "..=", bound )     (* v0.42 *)
             | ( ".." | "..=" ), bound ;
bound        = [ "-" ], int ;
binding      = ident, [ ":", pattern ] | "_" ;                 (* nested: v0.31; "_": v0.81 *)
tuple pattern = "(", pattern, ",", pattern, { ",", pattern }, ")" ;   (* v0.37 *)
                     (* in `for` and `:=`, each element is an ident, "_", a tuple pattern, or a fields pattern (v0.66) *)
fields pattern = ident, "(", [ binding, { ",", binding } ], ")" ;   (* in `for` and `:=`: v0.66 *)
let          = [ "mut" ], ident, [ ":", type ], ":=", expr
             | [ "mut" ], tuple pattern, ":=", expr     (* v0.32; nested and `_`: v0.37 *)
             | [ "mut" ], fields pattern, ":=", expr ;  (* v0.66 *)
assign       = ident, "=", expr
             | ident, step, { step }, "=", expr ;
step         = "[", expr, "]" | ".", ident ;
echo         = "echo", "(", expr, ")" ;
return       = "return", [ expr ] ;                  (* bare: in a function that returns nothing, v0.72 *)
if           = "if", expr, block, [ "else", ( if | block ) ] ;
repeat       = "repeat", expr, block ;
while        = "while", expr, block ;
break        = "break" ;
continue     = "continue" ;
for          = "for", [ ident, "," ], ( ident | tuple pattern | fields pattern ), "in", expr, block ;
                                     (* index, range: v0.28; tuple pattern: v0.37; `&mut` map: v0.51; fields pattern: v0.66 *)

expr         = or ;
or           = and, { "||", and } ;
and          = equality, { "&&", equality } ;
equality     = relation, { ( "==" | "!=" ), relation } ;
relation     = range, { ( "<" | "<=" | ">" | ">=" ), range } ;
range        = addition, [ ( ".." | "..=" ), addition ] ;      (* a value: v0.58; one `..` only *)
addition     = multiplication, { ( "+" | "-" ), multiplication } ;
multiplication = unary, { ( "*" | "/" | "%" ), unary } ;
unary        = ( "-" | "!" ), unary | borrow | postfix ;
borrow       = "&", [ "mut" ], unary ;         (* call arguments, for sources, local initializers, returned borrows *)
postfix      = primary, { call | index | field | "?" } ;      (* "?" since v0.17 *)
call         = "(", [ arg list | field list ], ")" ;
index        = "[", expr, "]" ;
field        = ".", ( ident | int ) ;                   (* `t.0`: v0.32 *)
field list   = ident, ":", expr, { ",", ident, ":", expr }, [ ",", "..", expr ]   (* struct literal *)
             | "..", expr ;                                    (* `..base`: v0.41 *)
arg list     = expr, { ",", expr } ;
primary      = int | float | decimal | string | "true" | "false" | ident
             | "(", expr, ")" | array
             | "(", expr, ",", expr, { ",", expr }, ")"    (* tuple, v0.32 *)
             | "clone", "(", expr, ")"
             | map | set
             | if expr | match expr                        (* v0.22 *)
             | closure                                     (* v0.25 *)
             | ( "int" | "float" | "string" | "bool" ), ? followed by "." ? ;   (* `int.label`, v0.50 *)
closure      = "fn", "(", [ closure param, { ",", closure param } ], ")",
               [ "->", type ], block ;                    (* types optional: v0.45 *)
closure param = ident, [ ":", type ] ;
if expr      = "if", expr, block, "else", ( if expr | block ) ;
match expr   = "match", expr, "{", { newline },
               { arm, { newline } }, [ "else", block, { newline } ], "}" ;
map          = "{", { newline }, [ expr, ":", expr,
               { { newline }, ",", { newline }, expr, ":", expr } ], { newline }, "}" ;  (* v0.19 *)
set          = "{", { newline }, expr, { { newline }, ",", { newline }, expr }, { newline }, "}" ;  (* v0.38 *)
array        = "[", [ arg list ], "]" ;
```

There are no trailing commas. There is no unary `+`. There is no semicolon.

`else if` is `else` followed by another `if`. Newlines between `}` and `else` are allowed.

A line that starts with `if` or `match` is the statement. The same words anywhere an expression is expected (after `:=` or `=`, after `return`, as a call argument, as an operand) are the expression form, described under "`if` and `match` as expressions (v0.22)" below.

## Structs (v0.12)

```sfr
struct Point {
    x: int,
    y: int
}

main {
    mut p := Point(x: 1, y: 2)
    p.x = p.y + 10
    echo(p)          (* Point(x: 12, y: 2) *)
}
```

A struct is declared at the top level, before or after the code that uses it. It has at least one field. Fields are separated by commas, newlines may surround them, and there is no trailing comma. Two fields with one name, or a struct with the name of another struct or of a function, is `SFR-E0007`.

A struct is built by calling its name with **named** fields, `Point(x: 1, y: 2)`. Every field is named exactly once, in any order (`SFR-E0041` otherwise, including for `Point(1, 2)`, `Point()`, and named arguments to a function). The field values run left to right in the order written. Named fields are why the literal uses parentheses rather than braces: `if p == Point(x: 0, y: 0) { ... }` is never ambiguous with the `if` block.

`value.field` reads a field (`SFR-E0040` if the struct has no such field or the value is not a struct). A place is a name followed by any mix of indexes and fields, so `p.x = 1`, `line.a.x = 1`, `shape.corners[0].y = 1`, and `ps[2].x = 1` are assignments, and `&p.x`, `&mut shape.corners[0]` are borrows. A struct type is written by its name: `p: Point`, `-> [Point]`, `xs: &mut Shape`. A name that no struct declares is `SFR-E0039`.

A struct may contain arrays of itself (`kids: [Tree]`) but not itself directly or through other structs (`SFR-E0042`), because no value of such a type could ever be built.

`echo` prints a struct as its literal: `Point(x: 1, y: 2)`, with string fields quoted. `==` and `!=` compare two values of the same struct field by field. Ordered comparisons do not accept structs. There are no methods, no default field values, no generics, and no field visibility in v0.12. Methods arrived in v0.14, generics in v0.16, and default field values and `..base` in v0.41.

`struct` is a reserved word since v0.12.

## Enums and `match` (v0.13)

```sfr
enum Shape {
    Circle(r: int),
    Rect(w: int, h: int),
    Empty
}

area(s: &Shape) -> int {
    match s {
        Circle(r) {
            return 3 * r * r
        }
        Rect(w, h: height) {
            return w * height
        }
        Empty {
            return 0
        }
    }
}
```

An enum is declared at the top level and has at least one variant. A variant has named fields in parentheses, or none. Variants are separated by commas, with no trailing comma. Enums, structs, and functions share one namespace (`SFR-E0007`). Variant names only need to be unique inside their enum.

A value names its enum: `Shape.Empty`, `Shape.Circle(r: 2)`. A variant with fields is built with every field named once, like a struct (`SFR-E0041`). `Shape.Circle`, `Shape.Circle(2)`, and `Shape.Empty()` are `SFR-E0041`. An unknown variant is `SFR-E0040`. A local with the enum's name hides the enum for the rest of its block.

`match subject { ... }` is a statement. The subject must be an enum value or a borrow of one (`SFR-E0043`), or since v0.27 an `int`, `string`, or `bool` (see "Matching values and guards"). Each arm names a variant of that enum, without the enum prefix, and may bind fields: `Circle(r)` binds field `r` to a local `r`, and `Rect(h: height)` binds it to `height`. An arm does not have to bind every field. Bindings are immutable copies. `else { ... }` matches every variant without an arm and must come last. A `match` without `else` must have an arm for every variant (`SFR-E0044`). A variant listed twice, an unknown variant, or an unknown field is `SFR-E0043`.

A `match` returns on every path when it covers every variant and every arm returns. `break` and `continue` inside an arm act on the enclosing loop.

`echo` prints a variant as its literal: `Shape.Circle(r: 2)`, `Shape.Empty`. `==` compares the variant, then the fields. There is no field access on an enum value (`SFR-E0040`); read fields with `match`.

An enum may contain itself, for example `enum List { Cons(head: int, tail: List), Nil }`, as long as some variant can be built without it. `enum Loop { More(next: Loop) }` cannot be built and is `SFR-E0042`.

`enum` and `match` are reserved words since v0.13.

## Matching values and guards (v0.27)

```sfr
describe(n: int) -> string {
    return match n {
        0 { "zero" }
        -1 { "minus one" }
        x if x % 2 == 0 { "even" }
        else { "odd" }
    }
}

size(o: Option[int]) -> string {
    return match o {
        Some(value) if value > 10 { "big" }
        Some(value) { "small" }
        None { "nothing" }
    }
}
```

A `match` takes an enum, an `int`, a `string`, or a `bool` (a borrow of one reads as the value), since v0.37 a tuple (see "Tuple patterns"), and since v0.66 a struct (see "Struct patterns"). Matching a `float`, an array, a map, or a set is `SFR-E0043`; use `if` / `else if`.

On an `int`, `string`, or `bool`, each arm is one of the following, or since v0.42 a range, several patterns separated by `|`, or `name @ pattern` (see "Or-patterns, range patterns, and `@` bindings (v0.42)"):

- a **literal** of the subject's type: an integer (`0`, `-1`), a plain string without interpolation (`"quit"`), or `true` / `false`. A literal of another type is `SFR-E0008`; anything that is not a single literal (`1 + 1`, `"{x}"`) is `SFR-E0043`. The arm runs when the subject equals it, as by `==`.
- a **name**, `n { ... }`, which matches every value and binds an immutable copy of it to `n` for the arm.

Any arm, on any subject, may have a **guard**: `pattern if cond { ... }`. The arm runs only when its pattern matches and `cond`, a `bool` (`SFR-E0026`), is true; otherwise the next arm is tried. Guards run in order, only after their pattern matched, and see the arm's bindings. A guard only reads: moving a value inside one is `SFR-E0034` (pass `&x` or `clone(x)`).

Exhaustiveness: a guarded arm covers nothing, since it may not run. A `match` on an enum still needs an unguarded arm for every variant or an `else`. On an `int` or `string` it needs an `else` or a name arm without a guard; on a `bool`, unguarded `true` and `false` arms also do (`SFR-E0044`). A value listed twice without a guard on the first, or any arm after a name arm without a guard (which matches everything), is `SFR-E0043`.

## Nested patterns (v0.31)

```sfr
describe(o: Option[Result[int, string]]) -> string {
    return match o {
        Some(value: Ok(value: 0)) { "zero" }
        Some(value: Ok(value: n)) { "number {n}" }
        Some(value: Err(error)) { "error {error}" }
        None { "nothing" }
    }
}
```

After `field:` in a pattern comes a name, which binds the field (or, renamed, `field: name`), or a nested pattern, which since v0.42 may also be a range, alternatives, or `name @ pattern`:

- a **literal**, `field: 0`, `field: "hi"`, `field: true`, for a field of type `int`, `string`, or `bool` (`SFR-E0008` for another literal type, `SFR-E0043` for a field of another type);
- a **variant** of the field's enum, `field: Some(value: n)`, with field patterns of its own, or a unit variant written by its name alone, `field: None`. `field: Label()`, with empty parentheses, is the variant `Label` whatever its fields hold;
- the field's **struct**, `center: Point(x: 0, y)`, whose own fields may again be patterns.

Patterns nest to any depth up to the nesting limit, which counts them since v0.42. A bare name after `field:` is that unit variant when the field's enum has one of that name, and a new binding otherwise. Field patterns are tested outermost first; the arm runs when they all match, and its names are bound as for any arm. Each name may be bound once per arm (`SFR-E0007`). Nested patterns are not allowed at the top of an arm for an `int`, `string`, or `bool` subject, which already takes literals.

Exhaustiveness looks inside nested patterns: `Some(value: Some(value: n))`, `Some(value: None)`, and `None` cover an `Option[Option[int]]`, and `Ok(value: true)`, `Ok(value: false)`, and `Err(error)` cover a `Result[bool, E]`. Since v0.37 arms may also cover a variant together through several fields, as `Pair(a: true, b)`, `Pair(a: false, b: true)`, and `Pair(a: false, b: false)` cover `Pair(a: bool, b: bool)`; before, that needed an `else`. An arm that matches every value of a variant makes any later arm for that variant `SFR-E0043`. The check counts its work: a `match` whose arms would take more than 1,000,000 steps to check, such as arms on a tuple of 30 `bool`s that split the cases at every element, is `SFR-E0046` (third review of v0.79), whose fix is to match on fewer values at once or to add an `else`.

### A name alone for the one field (v0.81)

```sfr
match inv.due {
    Some(d) { echo(d) }        (* the same as Some(value: d) *)
    None { echo("no date") }
}
```

In a pattern of a variant that has **exactly one field**, a name alone, or `_`, stands for that field: `Some(d)` is `Some(value: d)`, `Err(why)` is `Err(error: why)`, and `Circle(_)` is `Circle(radius: _)`. It holds for the variants of a program's own enums as for `Option` and `Result`, at the top of an arm, nested, in or-patterns, after `@`, and in `for` and `:=` for an enum with one variant (`Cents(c) := x`). `Some(value)`, the field's own name, means what it always did. The formatter knows no types and keeps either form as written.

A variant with two or more fields still names each of them (`Rect(w: a, h: b)`, or `Rect(w, h)`), and so does a struct: which field a new name means would be a guess. Anything but a name or `_` is still written after the field's name: `Some(value: 3)`, `Some(value: (a, b))`, `Some(value: Paid(on))`; without it there is one `SFR-E0005`, with the pattern to write.

Since `Some(d)` is `Some(value: d)`, a name that is a variant without fields of the field's enum is that variant: `Some(None)` on an `Option[Option[int]]` tests for `None`, does not cover the others, and is `SFR-E0092` in `for` and `:=`. A name that would bind every value while it reads as something else is `SFR-E0043`, with the pattern to write in its fix:

- a name that a local, a parameter, or a constant visible at the pattern has already, `Some(approved)` beside a parameter `approved`: it would take any value and reads as a test for one. The fix writes both, `Some(value) if value == approved` for the test and `Some(value: approved)` for a binding that hides the other one on purpose. A name that an earlier arm, `match`, or block bound is not in scope and is free;
- a variant with fields (`Some(Paid)`), or a variant of another enum;
- any other name that starts with a capital letter, or one letter away from a variant of the field's enum (`Some(Pendng)`);
- one letter away from the field's own name, when the arm never uses it but uses the field's name for something declared outside (`Circle(raduis) { radius * 2 }` in a function with a parameter `radius`). In `for` and `:=`, whose names live on in the block, it is enough that something outside has the field's name.

`docs/roadmap.md` has the decision and its reasons.

## Or-patterns, range patterns, and `@` bindings (v0.42)

```sfr
bucket(age: int) -> string {
    return match age {
        ..0 { "not born yet" }
        0..=12 { "child" }
        13..=19 { "teen" }
        n @ 20..=64 if n % 10 == 0 { "a round {n}" }
        20..65 { "adult" }
        else { "senior" }
    }
}

size(s: &Shape) -> int {
    return match s {
        Circle(r: n) | Square(side: n) { n }
        Label(text) { len(text) }
        Empty { 0 }
    }
}

code(o: Option[Option[int]]) -> int {
    return match o {
        None | Some(value: None) { 0 }
        Some(value: Some(value: n @ 1..=9)) { n }
        else { -1 }
    }
}
```

A pattern, at the top of an arm, after `field:`, or as an element of a tuple pattern in a `match` (v0.37), is one or more **alternatives** separated by `|`, optionally after `name @`.

- **Or-patterns.** `a | b | c` matches when one of its alternatives does; they are tried left to right, and the first that matches binds the arm's names. An alternative is anything a pattern was before v0.42: a variant (`Circle | Square` at the top of an arm on an enum, `Some(value: 0)`), a literal (`1 | 2 | 3`, `"y" | "yes"`, `true | false`), a name, `_`, a tuple pattern (`(0, _) | (_, 0)`), or a range. Every alternative must bind the same names, each at the same type (`SFR-E0065`): `Some(value: x) | None` is an error because `None` binds no `x`, and so are `1 | n` and `Circle(r: x) | Label(text: x)` when `r` is an `int` and `text` a `string`. A guard, `a | b if cond`, applies to the whole or-pattern after an alternative matched, and sees its names. Alternatives may nest: `Some(value: 1 | 2)`, `Some(value: Circle(r: n) | Square(side: n))`. `||` between alternatives is `SFR-E0005` with a fix.
- **Range patterns** match `int`s, with the bounds of `for` loops (v0.28): `1..=9` from 1 to 9, `0..10` from 0 up to but not including 10, and either end may be left open, `..0` (every `int` below 0), `..=0`, and `10..` (10 and above). A bound is an `int` literal, possibly negative (`-5..=-1`); a constant or any other expression is not a bound. A range on a `string`, `bool`, or enum subject, after a field of another type, or with a bound that is not an `int` (`"a"..="z"`, `1.5..=2.5`) is `SFR-E0043`. Ranges are `int`-only because they follow the `for` ranges, which take `int` bounds, and because a `match` takes no `float` or `decimal` (v0.27); between strings, a range would compare by Unicode scalar, which a guard says more clearly. A range that matches no value, `5..=1`, `5..5`, or `..-9223372036854775808`, is `SFR-E0043`. `5..=5` is the value 5.
- **`@` bindings.** `name @ pattern` matches what `pattern` matches and binds an immutable copy of the whole matched value to `name`: the subject at the top of an arm, the field after `field:`. `n @ 1..=9`, `whole @ Some(value: x)` (binding both the whole option and its value), `Some(value: inner @ None)`. The name has the owned type of the value, also when the subject is a borrow. Only one name comes before `@`, at the start of a pattern, and it covers every alternative after it: `n @ 1 | 2 | 3` binds `n` to whichever matched. `1 @ x`, `a @ b @ 1`, and `1 | n @ 2` are `SFR-E0005`. A name bound twice in one pattern, as in `x @ Some(value: x)`, is `SFR-E0007`.

Ownership: the subject is read, not moved, and every name a pattern binds is an owned copy, an `@` name included. So `whole @ Some(value: s)` gives two separate values that the body may move once each, and the subject stays usable after the `match` (see `memory-safety.md`).

Exhaustiveness: an or-pattern covers what each of its alternatives covers, so `None | Some(value: n)` covers an `Option`, `true | false` a `bool`, and nested alternatives count inside fields and tuple elements. The check of v0.37 works on rows of patterns, and an or-pattern stands for one row per alternative, so `(true, _) | (_, true)` and `(false, false)` cover a `(bool, bool)`, and without the second arm `SFR-E0044` names `(false, false)`. A range never makes a `match` exhaustive: on an `int`, an `else` or a name arm without a guard (`n`, or `all @ n`) is still needed, even when literals and ranges together span every `int`, such as `..0 | 0 | 1..` (`SFR-E0044`). `name @` does not change what a pattern covers. A literal or range alternative is `SFR-E0043` when unguarded earlier arms, or earlier alternatives of the same arm, already match every value of it: `1 | 1`, `5` after `1..=9`, `3..=4` after `1..=5`, `2..=8` after `1..=5 | 6..=9`. Ranges that only overlap, such as `1..=5` then `3..=9`, are fine, and the earlier one wins for the values they share. A variant alternative after a pattern that matches all of that variant is `SFR-E0043` too, as in `Circle | Circle(r: 1)`. In a `match` on a tuple, only an arm after one that matches every tuple, such as `_ | (1, 2)`, is reported this way; a tuple alternative that earlier ones already match is not. In a tuple, `SFR-E0044` names a missing `int` by the smallest value from 0 up that no literal or range takes, or else the largest below 0, such as `(-1, _)` after `(0..=9, _)` and `(10.., _)`, and by `_` when they take every `int`.

**Inside tuple patterns.** Each element of a tuple pattern (v0.37) in a `match` is a whole pattern, so it may have alternatives, a range, and `name @`, and a tuple pattern may itself be an alternative:

```sfr
label(p: (int, string)) -> string {
    return match p {
        (n @ 1..=9, "a" | "b") { "digit {n} with a or b" }
        (0 | 10..=19, s) { "zero or teen, {s}" }
        _ { "other" }
    }
}

either(p: (bool, bool)) -> string {
    return match p {
        (true, _) | (_, true) { "some" }
        (false, false) { "none" }
    }
}
```

Alternatives of tuple patterns bind the same names, as anywhere: `(x, 0) | (0, x)` binds `x` to the element that is not 0 (the first alternative that matches wins), and `(x, 0) | (0, y)` is `SFR-E0065`. A tuple pattern and a single value cannot be alternatives of one arm, since a `match` takes either tuples or values (`(1, 2) | 3` is `SFR-E0043`). Parentheses never group alternatives: `t @ ("x" | "y")` is a tuple pattern of one element, `SFR-E0005`; write `t @ "x" | "y"`. The patterns of `for (a, b) in ...` and `(a, b) := ...` stay as in v0.37, names, `_`, and tuple patterns, and since v0.66 struct patterns: there each name owns its part rather than a copy, and the pattern must match every value, so an or-pattern (even `_ | _`) or `name @` there is `SFR-E0043`, and a range is `SFR-E0092` (`SFR-E0043` before v0.66); use `match`.

The formatter writes `a | b`, `name @ pattern`, and ranges without spaces around `..` / `..=`.

## `if` and `match` as expressions (v0.22)

```sfr
grade(score: int) -> string {
    return if score >= 90 { "A" } else if score >= 70 { "C" } else { "F" }
}

area(s: &Shape) -> int {
    return match s {
        Circle(r) { 3 * r * r }
        Rect(w, h) { w * h }
        Empty { 0 }
    }
}

describe(o: Option[int]) -> string {
    n := match o {
        Some(value: n) { n }
        None { return "nothing" }
    }
    return "got {n}"
}
```

An `if` or a `match` in expression position has a value. Its branches are the same blocks as in the statement forms, and the last statement of a branch must be an expression: that expression is the branch's value. Statements may come before it (`doubled := n * 2` then `doubled`), and a branch may end in another `if` or `match`, which is then an expression too.

- An `if` used as a value needs an `else` (`SFR-E0052`). `else if` chains are fine.
- Every branch has the same type: the annotation or parameter type if there is one, otherwise the type of the first branch that yields a value. A branch of another type is `SFR-E0008`.
- A branch with no value is `SFR-E0052`: an empty block, or one that ends in `echo(...)`, an assignment, or a loop. A branch that ends in `return` is fine, as long as some other branch yields a value. If every branch leaves with `return`, the expression has no value and no type (`SFR-E0052`).
- A `match` used as a value follows the same arm rules as the statement: the subject is an enum or a borrow of one (`SFR-E0043`), and without `else` every variant needs an arm (`SFR-E0044`).
- `break` and `continue` cannot leave an `if` or `match` used as a value (`SFR-E0038`). A loop written inside a branch may use them freely.
- `return` and `?` leave the function from inside a branch, as they do anywhere else.
- Moves: the chosen branch's value moves out as the surrounding expression would use it, and bindings made inside a branch end with it. See `memory-safety.md`.
- `&` and `&mut` are not allowed in a branch's value (`SFR-E0032`).
- Operands: the formatter writes a value `if` or `match` in parentheses when it is an operand of an operator or the receiver of a call or index (`x + (if c { 1 } else { 2 })`).
- Interpolation: a string interpolation ends at the first `}`, so an `if` or `match` cannot be written inside `"{...}"`. Bind it to a local first.

## Methods (v0.14)

```sfr
impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    dist2(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }

    shift(self: &mut Point, dx: int) -> int {
        self.x = self.x + dx
        return self.x
    }
}

main {
    mut p := Point.origin()
    p.shift(3)
    echo(p.dist2())   (* 9 *)
}
```

`impl T { ... }` attaches functions to a struct or enum `T` declared anywhere in the file. A type may have several `impl` blocks. A function whose first parameter is named `self` is a **method**. `self` has type `T`, `&T`, or `&mut T` (`SFR-E0045` otherwise), and the method is called on a value: `p.dist2()`. Any other function in the block is an **associated function**, called on the type: `Point.origin()`. Variants, methods, and associated functions of one type share a namespace (`SFR-E0007`). An unknown method is `SFR-E0040`. An `impl` for an unknown type is `SFR-E0039`.

`value.m(args)` means `T.m(receiver, args)`, and that form may also be written directly: `Point.shift(&mut p, 3)`. The `self` type decides the receiver. `self: &T` lends the value (`&p`), `self: &mut T` lends it mutably (`&mut p`, so `p` must be `mut`), and `self: T` moves it. Every borrow rule applies to the receiver as to any argument, so `p.absorb(&p)` is `SFR-E0035`. An argument that only reads the receiver, `p.shift(p.x)`, is fine since v0.72: it is a value of its own before `shift` runs (`SFR-E0035` until v0.71). A borrowing method needs a named receiver or a returned borrow. `Point.origin().dist2()` is `SFR-E0032`; bind the value first. A method taking `self: T` accepts any value, including a temporary.

`impl` is a reserved word since v0.14. `self` is an ordinary name.
## Generics (v0.16)

```sfr
struct Pair[A, B] {
    first: A,
    second: B
}

first[T](xs: &[T]) -> &T {
    return &xs[0]
}

main {
    p := Pair(first: 1, second: "one")       (* Pair[int, string] *)
    nothing: Option[int] := Option.None
    nums := [3, 4]
    echo(first(&nums))                       (* 3: T is int *)
}
```

A function, struct, or enum may declare type parameters in brackets after its name. A type is written with its type arguments, `Pair[int, string]` or `Option[[int]]`, and the count must match (`SFR-E0048`). Inside an `impl T` block, `T`'s parameters are in scope: `impl Option { unwrap_or(self: Option[T], fallback: T) -> T { ... } }`.

Type arguments are never written at a use. They are inferred from the call's arguments, the literal's fields, or the expected type: `xs: [int] := empty()`, `x: Option[int] := Option.None`. A use that leaves one undetermined is `SFR-E0048`; add an annotation. Two uses that disagree, such as `same(1, "x")` for `same[T](a: T, b: T)`, are `SFR-E0008`.

Inside a generic item, nothing is known about a type parameter. A value of type `T` can be moved, borrowed, compared with `==` and `!=`, printed, and passed to `to_string`. Arithmetic and `<` on `T` are `SFR-E0008`. A `T` value is always moved, never copied implicitly, even if the caller uses `int`; `clone` copies it.

A type parameter never stands for a borrow (`SFR-E0031`). `wrap(&y)` for `wrap[T](a: T) -> [T]` is rejected, because generic code may store a `T` and borrows cannot be stored. Declare the parameter as `&T` to take a borrow.

## Traits (v0.23)

```sfr
trait Describe {
    describe(self: &Self) -> string
    sides(self: &Self) -> int
}

struct Square {
    side: int
}

impl Describe for Square {
    describe(self: &Square) -> string {
        return "square {self.side}"
    }

    sides(self: &Square) -> int {
        return 4
    }
}

announce[T: Describe](x: &T) -> string {
    return x.describe()
}

main {
    s := Square(side: 3)
    echo(announce(&s))       (* square 3 *)
}
```

A `trait` is a list of method signatures, one per line, with no bodies. Every method takes `self` first, typed `Self`, `&Self`, or `&mut Self` (`SFR-E0045` otherwise), so a trait has no associated functions. `Self` stands for the implementing type, in the trait and in any `impl` block.

`impl Trait for Type { ... }` implements a trait for a struct or enum, including a generic one (`impl Describe for Bag { size(self: &Bag[T]) -> int { ... } }`) and the prelude's `Option` and `Result`. It must define every method of the trait (`SFR-E0054` for a missing one), define nothing else (`SFR-E0055`), and give each method the trait's signature with `Self` replaced by the type (`SFR-E0056`), which includes how `self` is taken. A trait impl method cannot declare type parameters of its own. An unknown trait is `SFR-E0053`. Since v0.29 the type after `for` may also be `int`, `float`, `string`, or `bool` (see below); arrays and maps cannot implement a trait (`impl T for Map` is `SFR-E0039`).

The methods of a trait impl are registered like those of a plain `impl Type` block, so `s.describe()` and `Square.describe(&s)` work as in v0.14, and the methods of all `impl` blocks of a type share one namespace: two traits that both declare `go` cannot both be implemented for one type, and a trait method cannot have the name of an inherent method (`SFR-E0007`). Implementing one trait twice for a type is also `SFR-E0007`. Trait names share the namespace of types and functions.

A function may bound its type parameters: `[T: Describe]`, or `[T: Name + Score]` for several. Inside the function, a value of type `T` (or `&T`) has the methods of its bounds, called as usual (`x.describe()`); any other method is `SFR-E0040`, and so is a method two bounds both declare. A call to a function with bounds must use types that implement them (`SFR-E0057`). A type parameter of the caller counts only when the caller declared the same bound on it. Type arguments are still inferred, never written. Bounds are only allowed on functions and methods; `struct Bag[T: Describe]` is a syntax error. A trait alone is not a type: `x: &Describe` is `SFR-E0039`, whose fix suggests `&dyn Describe` (v0.56, see "Trait objects" below).

Dispatch through a bound is static. A call on a value whose type is known is the plain call to `Type.method`. A call through a bound is checked once, in the generic function, as a call to the trait's method with the receiver's type as `Self`. Before the program runs, each bounded function is copied once for every list of types it is called with, and in each copy the call names the implementing type's function. Nothing is looked up at run time; only a call on a `dyn` value (v0.56) is. At most 256 copies, each for type arguments of at most 64 parts, are made (`SFR-E0058`); this limit applies to all bounded functions of a program together. Ownership and borrowing are checked on the generic function as written, so an error in it is reported once; the borrow rules apply to a receiver unchanged. A type argument is never a borrow (`SFR-E0031`), and a trait signature may use `&Self` or `&mut Self` only as a whole parameter type or result, like any function.

`trait` is a reserved word since v0.23.

### Default methods and built-in types (v0.29)

```sfr
trait Label {
    label(self: &Self) -> string

    framed(self: &Self) -> string {
        return "[" + self.label() + "]"
    }
}

impl Label for int {
    label(self: &int) -> string {
        return "#{self}"
    }
}

main {
    echo(42.framed())     (* [#42] *)
}
```

A trait method with a body is a **default**. An `impl` of the trait may leave it out and get the default, or define it with the same signature to replace it (`SFR-E0056` otherwise). A method without a body must still be defined (`SFR-E0054`). Inside a default, `Self` is the implementing type, unknown to the default itself: `self` has the trait's methods, called as through a bound, and nothing else (`SFR-E0040`). A default body is type- and move-checked once, where it is written, whether or not any impl uses it. Dispatch stays static: each type that uses a default gets its own copy before the program runs, as a bounded generic function does.

`int`, `float`, `string`, and `bool` can implement traits: `impl Label for int { ... }`, with `self: &int` and so on. Their methods are called like any other, `42.framed()`, `n.label()`, and they satisfy bounds: `show[T: Label](x: &T)` accepts `&n` for an `int` `n`. A built-in type has no `impl` block of its own (`impl int { ... }` is `SFR-E0039`), and arrays and maps still cannot implement a trait.

### Trait objects (v0.56)

```sfr
trait Shape {
    area(self: &Self) -> int
}

struct Circle {
    r: int
}

struct Square {
    side: int
}

impl Shape for Circle {
    area(self: &Circle) -> int {
        return 3 * self.r * self.r
    }
}

impl Shape for Square {
    area(self: &Square) -> int {
        return self.side * self.side
    }
}

total(shapes: &[dyn Shape]) -> int {
    mut sum := 0
    for s in &shapes {
        sum = sum + s.area()
    }
    return sum
}

main {
    shapes: [dyn Shape] := [Circle(r: 1), Square(side: 2)]
    echo(total(&shapes))      (* 7 *)
}
```

`dyn Trait` is a type: a value of any type that implements `Trait`, whose concrete type is known only when the program runs. It may stand wherever a type does: a local, a parameter, a result, a field, an array element, a map value, a type argument (`Option[dyn Shape]`), a tuple element, or a constant. `dyn A + B` names several traits; the value implements all of them, and the order does not matter (`dyn B + A` is the same type). A trait reached through an import alias is written `dyn geo.Shape`. `dyn` is not a reserved word: it is a keyword only at the start of a type and before a name, so a local, function, or struct may still be called `dyn`.

A value **converts** to `dyn Trait` where that type is expected, and only there: in an annotated `:=`, an argument, a `return`, a field of a struct literal, an element of an array literal whose type is known, and an assignment. Its type must implement every trait after `dyn` (`SFR-E0008` otherwise, with a fix that suggests the `impl`). `&Circle` converts to `&dyn Shape` the same way, but `&mut Circle` does not convert to `&mut dyn Shape`, since the callee could store a `Square` through it. A `dyn A + B` converts to `dyn A`. An array, map, or `Option` of `Circle` does not convert to one of `dyn Shape`: the elements convert one by one where they are written, so `xs: [dyn Shape] := [c1, c2]` works but `ys: [dyn Shape] := circles` does not. An array literal without a type whose elements have different types stays `SFR-E0008`; when the types share a trait, its fix suggests `xs: [dyn Shape] := [...]`.

A `dyn` value has the methods of its traits and nothing else: a call of any other method, the concrete type's own methods included, and a field read are `SFR-E0040`, as is a method that two of its traits both declare. A call runs the method of the value's concrete type, found when the program runs; a default method runs as that type's copy, so an override wins. A method that takes `self` by value consumes the `dyn`. A `dyn` value satisfies a bound on any of its traits, `show[T: Shape](x: &T)` accepts `&s` for `s: dyn Shape`; it does not satisfy a bound on another trait (`SFR-E0057`), even when the concrete type would.

Only some traits can follow `dyn` (`SFR-E0079`): every method, defaults included, must take `self` first and must not mention `Self` anywhere else, in another parameter or in the result. `same(self: &Self, other: &Self) -> bool` and `copy(self: &Self) -> Self` need the concrete type, which a bound gives: use `[T: Trait]` there. A name after `dyn` that is not a trait (a struct, an enum, a type parameter, a built-in type, or nothing) is `SFR-E0053`.

There is no downcasting. `match` on a `dyn` value, or a pattern that would look inside one (a variant, struct, literal, range, or tuple pattern where the value is a `dyn`), is `SFR-E0080`; a name or `_` may still bind it. When the set of types is closed, an enum with a variant per type is the tool. `echo` and interpolation print the concrete value, `Circle(r: 1)`. `==`, `!=`, `contains`, and `assert_eq` on anything that holds a `dyn` are `SFR-E0008`, as are ordering and map keys or set values of such a type. Generic code compares a type parameter's values as before, so for a `dyn` it compares the concrete values, and values of two different types are unequal.

## Tuples (v0.32)

```sfr
divmod(a: int, b: int) -> (int, int) {
    return (a / b, a % b)
}

main {
    (q, r) := divmod(17, 5)
    t := ("ada", 36)
    echo("{t.0} is {t.1}")
}
```

A tuple groups two or more values of any types: `(1, "a")` has type `(int, string)`. Parentheses around one value only group, so `(x)` is `x`, and a tuple type with fewer than two elements is `SFR-E0005`. `t.0`, `t.1`, ... read an element (`SFR-E0040` past the end), and since they are places, `t.0 = v` and `&mut t.1` work as for struct fields. `t.0.1` reads an element of an element.

`(a, b) := t` takes a tuple apart into one binding per element, all immutable, or all mutable with `mut (a, b) := t`. The tuple must have exactly that many elements (`SFR-E0008`), and each name may appear once (`SFR-E0007`). The tuple is moved; each name owns its element. Since v0.37 an element may be `_` or a tuple pattern, `(q, _) := divmod(17, 5)` or `(a, (b, c)) := t`; see "Tuple patterns".

A tuple moves like a struct, and moving one non-copy element out of a stored tuple is `SFR-E0029`, as for a field: take the tuple apart, or `clone` the element. `==` compares tuples element by element, and `echo` prints `(1, "a")`. A tuple cannot be a map key, cannot hold a borrow, and a struct cannot contain itself through one (`SFR-E0042`).

## Tuple patterns (v0.37)

```sfr
fizz(n: int) -> string {
    return match (n % 3, n % 5) {
        (0, 0) { "FizzBuzz" }
        (0, _) { "Fizz" }
        (_, 0) { "Buzz" }
        _ { to_string(n) }
    }
}

main {
    stock := [("apples", (3, 50)), ("pears", (0, 75))]
    for i, (fruit, (count, _)) in &stock {
        echo("{i}. {count} {fruit}")
    }
    (q, _) := (17 / 5, 17 % 5)
    echo(q)
}
```

A tuple pattern, `(p, p, ...)`, has one pattern per element of a tuple, and at least two (`SFR-E0005`). Each element is a name, which binds that element; `_`, which matches anything and binds nothing, so it may appear any number of times; or a nested pattern: another tuple pattern, a literal, or a variant or struct pattern as after `field:` (see "Nested patterns"), and in a `match`, since v0.42, a range, an or-pattern, or `name @ pattern`. A tuple pattern for a value that is not a tuple of exactly that many elements is `SFR-E0008`, and a name bound twice in one pattern is `SFR-E0007`. Tuple patterns appear in four places.

**`for (a, b) in xs`** and **`for i, (a, b) in xs`** take each element apart, over an array, a borrowed array, or the values of a map (`for key, (lo, hi) in &m`). A map's keys are not tuples, so `for (k, v) in &m` is `SFR-E0008`; write `for k, v in &m`. The names are immutable (`SFR-E0012`). Over `xs`, the array moves into the loop and each name owns its part. Over `&xs`, each name is an owned copy of its part, which the body may move, while `xs` stays borrowed and cannot change during the loop (`SFR-E0035`). A loop over `&mut xs` cannot take its elements apart (`SFR-E0043`): name the element, `for p in &mut xs`, and write `p.0 = ...`. The same holds for the values of `for key, value in &mut m` (v0.51). As with `for v in p`, looping over a borrowed parameter `p` without `&` would move out of the borrow (`SFR-E0034`); write `for (a, b) in &p`.

**`(a, (b, _)) := t`** takes a tuple apart, as in v0.32, with nested tuple patterns and `_`. With `mut`, every name it binds is mutable. The tuple moves, and each name owns its part. A borrowed tuple cannot be moved, so `(a, b) := p` with `p: &(int, string)` is `SFR-E0034`, as `x := p` is; take apart `clone(p)`.

In `for` and `:=` the pattern must match every value, so its elements are names, `_`, tuple patterns, and since v0.66 struct patterns and the patterns of a variant of an enum with that one variant (see "Struct patterns"). A literal, a range, or a variant of an enum with other variants there is `SFR-E0092` (use `match`; before v0.66 these were `SFR-E0043`), and an or-pattern or a `name @` binding (v0.42) is `SFR-E0043`. A bare name there always binds, even one that names a unit variant in a `match`.

**`match` on a tuple**, or a borrow of one, takes tuple arms, `(0, y) { ... }`, and name arms, `t { ... }`, which bind a copy of the whole tuple; `_ { ... }` matches it too but binds nothing. Any arm may have a guard. Elements are tested left to right, each from the outside in, and the arm's names are immutable copies, as in any arm. A literal or variant arm on a tuple, and a tuple arm in a `match` on anything else, are `SFR-E0043`. A `match` on a tuple is exhaustive with an `else`, a name arm without a guard, or unguarded tuple arms that together cover every value: `(true, true)`, `(true, false)`, and `(false, _)` cover a `(bool, bool)`, and `(Some(value: n), s)` and `(None, _)` cover an `(Option[int], string)`. Otherwise it is `SFR-E0044`, which names one value no arm matches, such as `(false, false)`. An arm or `else` after an unguarded arm that matches every tuple is `SFR-E0043`. A `match` reads its subject, and a tuple written as the subject, `match (a, b)`, reads each part, so `a` and `b` stay usable afterwards and may be loop borrows; a call inside it still moves its arguments, and a tuple bound to a name first has already moved its parts.

**After `field:`**, a tuple pattern matches a field that holds a tuple, `Line(from: (0, 0), to)`, and `_` matches a field without binding it, `Some(value: _)`.

`_` is only special in patterns: `for _ in 0..3` and `_ := f()` still bind an ordinary name `_`.

A constant tuple, or an array of them (v0.36), is taken apart and matched like any other value; each use is a copy, so the constant stays whole. Patterns compare only against literals: a name in a pattern always binds, even one that names a constant, and shadows it inside the arm or loop.

## Struct patterns (v0.66)

```sfr
struct Point {
    x: int,
    y: int
}

enum Celsius {
    C(degrees: int)
}

where(p: &Point) -> string {
    return match p {
        Point(x: 0, y: 0) { "the origin" }
        Point(x: 0, y) { "on the y axis at {y}" }
        Point(x, y) { "at ({x}, {y})" }
    }
}

main {
    points := [Point(x: 0, y: 4), Point(x: 1, y: 2)]
    for Point(x, y: up) in &points {
        echo(x + up)
    }
    Point(x) := Point(x: 5, y: 6)
    C(degrees) := Celsius.C(degrees: 21)
    echo(where(&points[0]))
}
```

A struct pattern is written as a variant pattern is (v0.13, nested since v0.31): the struct's declared name, then its fields in parentheses. `field` alone binds the field to a local of the same name, `field: name` binds it to another name, and `field: pattern` matches the field against any pattern that may stand after `field:` (see "Nested patterns"). A field left out matches anything, so `Point()` matches every `Point`, and there is no `..` to say "the rest": variant patterns never needed one. A field named twice, or a name bound twice, is `SFR-E0007`; a field the struct does not have is `SFR-E0043`. A struct named through an import alias or as another name in an import list is still written by its declared name, as variants are.

**`match` on a struct**, or a borrow of one (`&` or `&mut`), takes struct arms, `Point(x: 0, y) { ... }`, the struct's name alone, `Point { ... }`, which matches every value as `Point()` does (and as a variant named alone does on an enum; the formatter writes `Point()` at the top of an arm that way), name arms, which bind a copy of the whole value, and `_`. Any arm may have a guard. Fields are tested in the order written, each from the outside in, and the arm's names are immutable copies, as in any arm; the subject stays usable after the `match`. A pattern naming another struct or a variant, a literal or range arm, and a struct arm in a `match` on anything but a struct are `SFR-E0043`; a tuple arm on a struct is `SFR-E0008`. Exhaustiveness is that of tuples: a struct pattern whose fields all match anything covers the type, and arms may cover it together, field by field, so `Flags(a: true, b)`, `Flags(a: false, b: true)`, and `Flags(a: false, b: false)` cover a struct of two `bool`s. Otherwise it is `SFR-E0044`, which names one value no arm matches, such as `Point(x: 1)` (fields that may be anything are left out). An arm or `else` after an unguarded arm that matches every value is `SFR-E0043`.

**`Point(x, y) := p`** takes a struct apart, as `(a, b) := t` takes a tuple apart: each field named is bound, immutable, or mutable with `mut Point(x, y) := p`, and fields left out are not bound. **`for Point(x, y) in xs`**, `for i, Point(x) in &xs`, and `for key, Point(x) in &m` take each element (or map value) apart. Struct and tuple patterns nest inside each other here: `Seg(from: (a, b), to: Point(x)) := s`, `(Point(x), n) := pair`. The pattern of a variant may be used the same way when its enum has no other variant, `C(degrees) := reading` for `enum Celsius { C(degrees: int) }`, since it then matches every value.

The pattern of `for` or `:=` must match every value. A literal (`Point(x: 0, y) := p`), a range, or a variant of an enum with other variants (`Some(value) := o`, also nested, `Labeled(shape: Circle(r)) := l`) is `SFR-E0092`, whose fix is a `match` with an arm for the pattern and one for the rest; an or-pattern or `name @` there is `SFR-E0043`. A pattern for a value of another type is `SFR-E0043`. A bare name after `field:` always binds there, even one spelled like a unit variant.

Ownership is that of tuple patterns (see `memory-safety.md`): `:=` and a loop without `&` move the value, and each name owns its field, so using `p` after `Point(x) := p` is `SFR-E0028`; in a loop over `&xs` the names are owned copies and `xs` stays borrowed; a loop over `&mut xs` cannot take its elements apart (`SFR-E0043`), so name the element, `for p in &mut xs`, and write `p.x = ...`; and a borrowed struct cannot be taken apart with `:=` (`SFR-E0034`): take apart `clone(p)`.

The formatter writes struct patterns as variant patterns, `Point(x, y: b)`, in `match`, `for`, and `:=`. Positional patterns, `Point(0, y)`, are not part of the grammar.

## Closures and function values (v0.25)

```sfr
inc(n: int) -> int {
    return n + 1
}

apply(f: fn(int) -> int, x: int) -> int {
    return f(x)
}

adder(n: int) -> fn(int) -> int {
    return fn(x: int) -> int { x + n }
}

main {
    echo(apply(inc, 1))                       (* 2: a function is a value *)
    add5 := adder(5)
    echo(add5(10))                            (* 15 *)
    nums := [1, 2, 3]
    echo(map(&nums, fn(n: int) -> int { n * n }))   (* [1, 4, 9] *)
}
```

`fn(A, B) -> R` is the type of a function value. A parameter of a function type may be a whole borrow, `fn(&[int]) -> int`, as for a declared function; the result may not hold one (`SFR-E0031`). Function values can be passed, returned, bound, and stored in arrays, maps, structs, and enums. They are copied, like `int`, never moved.

A **closure** is written `fn(params) -> type { body }`, with its parameter and result types written out as for a declared function, or, since v0.45, with some or all of them left out (see "Closures with inferred signatures (v0.45)" below). The body is a block like a branch of an `if` used as a value: its last expression is the result, statements may come before it, and a trailing `if` or `match` is an expression. The body may instead `return` on every path. A body with neither is `SFR-E0015`. Inside the body, `return` and `?` leave the closure, not the function around it, and `break` and `continue` cannot reach a loop outside it (`SFR-E0038`).

A closure may use the locals and parameters around it: its **captures**. Each capture is copied into the closure (for a copied type: `int`, `bool`, `string` since v0.68, function values, and the other scalars) or moved into it (anything else) when the closure is made, so a captured array is gone from the outer code afterwards (`SFR-E0028`; capture a `clone` to keep it), and capturing an outer value inside a loop is `SFR-E0030`. Every call starts from a fresh copy of the captures, so the body may read or move them. Assigning a capture, or lending it as `&mut`, is a change of the local itself, allowed only for a `mut` local and a closure passed straight to a call (v0.62, see "Closures that change their captures" below); otherwise it is `SFR-E0012` or `SFR-E0033` when the local is not `mut`, and `SFR-E0088` when the closure is kept. A closure cannot capture a borrow, such as a `&T` parameter, `self` in a method, a borrow local, or the variable of `for v in &xs` (`SFR-E0060`); copy what it needs into a local first.

A **declared function** is a value of its function type when named without a call: `apply(inc, 1)`. A built-in is not a value (`SFR-E0010`); wrap it in a closure, which the diagnostic's fix writes with the built-in's own types (v0.54). A function that returns a borrow is not one either (`SFR-E0031`). Since v0.50 a generic function is a value where the expected function type fixes its type parameters, and a method or associated function is one too, named through its type: see "Methods as values (v0.50)" below.

A call `f(args)` calls the local `f` when there is one of a function type, which takes precedence over a function or built-in of the same name; otherwise the function `f`. Any expression of a function type can be called: `adder(5)(10)`, `steps[0](1)`, and, when a struct has no method of that name, a field: `button.on_press(1)`. Calling a value of another type is `SFR-E0010`, with the wrong number of arguments `SFR-E0009`. Function values cannot be compared with `==`, `!=`, `assert_eq`, or `contains` (`SFR-E0008`). `echo` prints a function value as `<fn>`, or `<fn name>` for a declared function (`<fn Point.norm>` for a method, v0.50).

`fn` is a reserved word since v0.25.

The prelude (v0.25) adds functions over arrays, written in SARFAR. Each borrows the array and calls `f` on a copy of each element:

| Call | Result |
| --- | --- |
| `map(&xs, f: fn(T) -> U)` | `[U]`: `f` of each element, in order |
| `filter(&xs, keep: fn(T) -> bool)` | `[T]`: the elements `keep` accepts |
| `fold(&xs, init: A, combine: fn(A, T) -> A)` | `A`: `combine` applied left to right, starting from `init` (the parameter was `step` until v0.58) |
| `any(&xs, test: fn(T) -> bool)`, `all(&xs, test)` | `bool` |
| `count(&xs, test: fn(T) -> bool)` | `int`: how many elements pass (v0.33) |
| `position(&xs, test: fn(T) -> bool)` | `Option[int]`: the index of the first element that passes (v0.33) |
| `sort_by(&mut xs, before: fn(T, T) -> bool)` | `int`: sorts in place so that no element comes after one it is `before`, keeping equal elements in order (a stable merge sort), and returns the length (v0.33) |

A program that declares a function, type, or trait with one of these names uses its own instead, and the prelude itself always calls the built-ins, so redefining `push` does not change `map`.

### Closures with inferred signatures (v0.45)

```sfr
struct Person {
    name: string,
    age: int
}

adder(n: int) -> fn(int) -> int {
    return fn(x) { x + n }                     (* x: int, from the return type *)
}

main {
    nums := [1, 2, 3]
    echo(map(&nums, fn(x) { x * 2 }))          (* [2, 4, 6] *)
    echo(fold(&nums, 0, fn(sum, n) { sum + n }))   (* 6 *)
    mut people := [Person(name: "Ada", age: 36), Person(name: "Bo", age: 9)]
    sort_by(&mut people, fn(a, b) { a.age < b.age })
    echo(Option.Some(value: 41).map(fn(n) { n + 1 }))   (* Option.Some(value: 42) *)
    double: fn(int) -> int := fn(x) { x * 2 }
    triple := fn(x: int) { x * 3 }            (* fn(int) -> int: the result from the body *)
}
```

A closure may leave out the type of any parameter, `fn(x) { ... }`, and its result type, by leaving out `-> type`. Only the annotations are optional; the closure is otherwise written as before, and a closure with every type written means what it always did. Some parameters may be written and others not: `fn(total: int, w) { total + len(w) }`.

A left-out parameter type comes from the function type the closure is expected to have where it is written: the parameter type of the function or method it is passed to (`map(&xs, fn(x) { ... })`, `opt.map(fn(n) { ... })`), a `:=` with a declared function type, the variable it is assigned to, the return type of the function it is returned from, a struct field of function type, or an element of a typed array or map. When the function called is generic, its type parameters come from the other arguments, as described in `types.md`. A written parameter type must be the one the expected type gives (`SFR-E0008`), and a closure with a type left out must have one parameter per parameter of the expected type (`SFR-E0009`). Where no function type is expected, as for `f := fn(x) { x }` or a closure called where it is written, or where the expected type leaves a parameter's type undetermined, the closure is `SFR-E0069`; write the type.

A left-out result type is the expected one when that is known, and the body must have it. Otherwise it is inferred from the body, as for the branches of an `if` or `match` used as a value: the first `return` value or the body's value sets it, and every other one must agree (`SFR-E0008`). So `fn(x: int) { x * 3 }` needs no expected type at all. The formatter prints a closure as it is written, without the inferred types.

### Closures that change their captures (v0.62)

```sfr
main {
    words := ["pear", "fig", "plum"]
    mut letters := 0
    mut seen: [string] := []
    long := count(&words, fn(w) {
        letters = letters + len(w)       (* assigns a mut local outside *)
        push(&mut seen, clone(w))        (* lends one as &mut *)
        len(w) > 3
    })
    echo("{long} long, {letters} letters, {seen}")

    mut xs := [3, 1, 2]
    mut compared := 0
    sort_by(&mut xs, fn(a, b) {
        compared = compared + 1
        a < b
    })
}
```

A closure **changes** a capture when its body assigns it (`total = ...`), assigns a part of it (`counts[i] = ...`, `p.x = ...`), or lends it as `&mut`, which includes a `&mut self` method (`tally.add(&w)`, `freq.insert(k, v)`) and `for v in &mut xs`. That is allowed when both hold:

- **The local is `mut`** and owned. A local that is not `mut` is `SFR-E0012` (`SFR-E0033` for `&mut`), with a fix that declares it `mut`. A borrow is never captured (`SFR-E0060`), so a `&mut` parameter cannot be changed from a closure; pass it on as an argument instead.
- **The closure is written straight as an argument** of a call of a declared function, a method of a type included, whose parameter there **only calls** the function it is given. A parameter only calls it when its type is written as a function type and every use of it in the body calls it, `f(x)`, or passes it, alone, to a parameter of a declared function that only calls it too, itself included. The prelude's `map`, `filter`, `fold`, `any`, `all`, `count`, `position`, and `sort_by`, and the `Option` and `Result` combinators, all qualify. Anywhere else is `SFR-E0088`: bound with `:=`, returned, stored in a struct, array, map, or tuple, called where it is written, or passed to a function value, a method called through a bound or on a `dyn`, a type parameter (`x: T`), or a function that may keep it (binds it, returns it, stores it, captures it, passes it to a function value or to itself as an argument).

Such a closure holds a `&mut` loan of each local it changes for the call it is passed to, so the call follows the rules of `&mut local` in that argument: no other argument may mention the local (`SFR-E0035`), two closures changing the same local in one call are `SFR-E0089`, and a loop or a borrow local that lends the local blocks it. Inside the body the local is that loan: reading it copies, and moving it out is `SFR-E0034`. The closure's other captures are copied or moved in as before, and a closure that changes only its own locals, or those of a closure it is inside, may be kept as always. There is no new syntax: the closure is written as any other, and the formatter prints it as written. Every closure still has a result, since every function type does; `each(&xs, fn(x) { ... })` without one would need a change to function syntax, which this does not make.

### Methods as values (v0.50)

```sfr
struct Point {
    x: int,
    y: int
}

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    norm(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }

    closer(self: &Point, other: &Point) -> bool {
        return self.norm() < other.norm()
    }
}

main {
    make := Point.origin                       (* fn() -> Point *)
    mut points := [Point(x: 3, y: 4), make()]
    norm := Point.norm                         (* fn(&Point) -> int *)
    echo(norm(&points[0]))                     (* 25 *)
    echo(map(&points, Point.norm))             (* [25, 0] *)
    sort_by(&mut points, Point.closer)
    nums := [1, 2]
    echo(map(&nums, int.label))                (* a trait method of `int` *)
}
```

`Type.name` without a call, where `name` is a method or associated function of `Type`, is a function value. An associated function has its own type: `Point.origin` is a `fn() -> Point`. A method takes its receiver as its first parameter, typed as `self` is, so `Point.norm` is a `fn(&Point) -> int` and a `shift(self: &mut Point, dx: int)` is a `fn(&mut Point, int) -> int`. Calling the value is calling the method with the receiver written first: `norm(&p)` is `p.norm()`. The receivers that work are the types an `impl` can name: a struct or an enum of the program (an enum's variant of the same name cannot exist, `SFR-E0007`, so `Shape.Empty` stays the variant), including the prelude's `Option` and `Result`; and, for the methods of their trait impls, `int`, `float`, `string`, `bool` (written as the keyword, `int.label`, which also allows the call `int.label(&n)`), and `money`. A trait's method is named through a type that implements it, `Square.describe`, and that includes a default method the impl does not replace. A trait itself (`Describe.describe`), a type parameter, `decimal`, arrays, maps, and sets have no method values; for a trait that is `SFR-E0073`, whose fix writes the closure that calls the method on any `dyn Describe` (v0.56), and calling `Describe.describe(&x)` is `SFR-E0040`. A local of the same name as the type hides it, as for `Type.name(...)`. An unknown name is `SFR-E0040`.

A method value is a function value like any other: it can be passed, returned, stored, and captured, and the rules of function values hold (no comparison, and a closure still cannot capture a borrow, `SFR-E0060`). It is not a constant (`SFR-E0062`).

Two rules make the common uses work:

- **Lending.** Where the expected function type takes a parameter by value, `T`, and the function named takes it as `&T`, the value is used at the expected type: it takes its argument like a `fn(T)` and lends it for the call. So `map(&points, Point.norm)` works, though `map` calls its `f: fn(T) -> U` with a copy of each element, and so does `sort_by(&mut people, Person.older)` for `older(self: &Person, other: &Person)`. This holds for any declared function named as a value (`map(&points, size)` for `size(p: &Point)`), not for a local or a closure, whose type is fixed. A `&mut T` parameter is never lent this way, as a change to the copy would be lost: `map(&counters, Counter.bump)` for `bump(self: &mut Counter)` is `SFR-E0008`; loop with `for c in &mut counters` instead.
- **Type arguments.** A generic function, or a method of a generic type (`Pair.swap`, `Option.is_some`), takes its type arguments from the function type expected where it is named, as `Option.None` does: `map(&pairs, Pair.swap)`, or `flip: fn(Pair[int, string]) -> Pair[string, int] := Pair.swap`. Where nothing fixes them, as in `f := Pair.swap` or `f := same` for `same[T]`, it is `SFR-E0010`. A function or method with trait bounds is never a value (`SFR-E0010`): it is copied for each type before the program runs.

A by-value `self` method consumes its argument when the value is called, as the method call does: after `pair := Point.into_pair` and `pair(p)`, `p` is moved. A method that returns a borrow is not a value (`SFR-E0031`).

`value.method` without a call was `SFR-E0073` before v0.65; it is now a bound method, below. A struct field of function type is still read as `button.on_press`.

### Bound methods and variants as functions (v0.65)

```sfr
main {
    home := Point(x: 1, y: 1)
    echo(map(&stops, home.dist))               (* `home.dist` holds a copy of `home` *)
    size := home.norm                          (* a `fn() -> int` *)
    mut tally := Tally(seen: 0)
    echo(map(&lengths, tally.add))             (* `add(self: &mut Tally, ...)` changes `tally` *)
    echo(map(&radii, Shape.Circle))            (* a variant is a function of its fields *)
    echo(map(&lengths, Option.Some))
}
```

There is no new syntax: `value.method` and `Enum.Variant` are written as before, and the formatter prints them as written.

`value.method` without a call, where `method` is a method of the value's type and not a field, is a **bound method**: a function value with the method's parameters after `self`, holding the receiver. It is the closure `fn(a, ...) { value.method(a, ...) }`, and has every rule of that closure. `home.dist` is a `fn(&Point) -> int` for `dist(self: &Point, other: &Point) -> int`, and lends its argument where a `fn(Point) -> int` is expected, as `Point.dist` does. What it holds follows `self`:

- `self: &T` holds a copy of the receiver, taken when the value is made. The receiver stays usable, a later change to it is not seen by the value, and the value may be bound, returned, and stored. The receiver may be a borrow (`self.norm` inside a method).
- `self: T` moves the receiver in, so a later use of it is `SFR-E0028`; each call starts from a fresh copy, as a closure's does. A borrow cannot be moved in (`SFR-E0060`).
- `self: &mut T` holds a `&mut` loan of the receiver, as a closure that changes a capture does (v0.62): the receiver is a `mut` local (`SFR-E0033`), and the value may only be written straight as an argument of a call whose parameter only calls it, `times(3, c.bump)`, never bound, returned, or stored (`SFR-E0088`).

The receiver is a local or fields of one, `p.norm` or `game.player.norm`; the local is what the value captures. Any other receiver, such as `Point.origin().norm`, `points[0].norm`, or `clone(p).norm`, is `SFR-E0091`: bind it to a local first. Bound methods work for structs, enums, trait methods of built-in types (`n.label`), `dyn` values (`s.area`), and type parameters with a bound (`x.describe`). An associated function taken from a value (`p.origin`) and a map's or set's built-in method (`m.get`) are still `SFR-E0073`.

`Enum.Variant` without its fields, for a variant that has fields, is the function that builds it, where a function type or nothing in particular is expected: its parameters are the fields in their declared order, so `Shape.Circle` is a `fn(int) -> Shape` and `Shape.Rect` a `fn(int, int) -> Shape` for `Rect(w: int, h: int)`. A generic enum's variant (`Option.Some`, `Result.Ok`, `Result.Err`) takes its type arguments from the expected function type, and is `SFR-E0010` where nothing fixes them (`f := Option.Some`). Where a value of another type is expected, `s: Shape := Shape.Circle` is still `SFR-E0041`. Neither a bound method nor a variant's function is a constant (`SFR-E0062`).

## Tests (v0.24)

```sfr
add(a: int, b: int) -> int {
    return a + b
}

test "add handles negatives" {
    assert_eq(add(-2, 2), 0)
    assert(add(-2, -2) < 0)
}
```

`test "name" { ... }` is a top-level item, like `main`, and its body follows `main`'s rules: `return` is `SFR-E0016`, and a failed `?` stops it with `SFR-E0050`. The name is a plain, non-empty string without interpolation (`SFR-E0005`), and two tests with one name are `SFR-E0007`. Test names are not functions and live apart from the namespace of functions and types. `test` is special only at the start of a top-level item and before a string, so it stays an ordinary name everywhere else (`test(n: int) -> int`, `test := 1`).

`sarfar check` and `sarfar run` type- and move-check every test, and `run` never runs one. A file that declares `test` blocks itself and has no `main` is a test file (v0.47): `sarfar check` and the language server accept it, and `sarfar run` reports `SFR-E0013` with a fix that says to use `sarfar test`. Tests in a file it imports do not make a file a test file. `sarfar test <file>` checks the program without requiring `main`, then runs each test in program order (imported files' tests first, as their items come first), each in a fresh interpreter: a test sees only its own locals, and `main` does not run. A test passes when its block runs to the end. A failed `assert`, or any other run-time error, fails that test only. See `docs/cli.md` and `docs/diagnostics.md` for the report.

Since v0.40, `sarfar test <dir>` runs every `.sfr` file under the directory that declares a `test` block itself, in order of path, each as `sarfar test <file>` would, and reports them together. Hidden files and directories (names starting with `.`) are left out, though a hidden directory named on the command line runs; a symbolic link to a directory is not followed, and one to a file counts as that file. Only regular files are read, so a named pipe or a device called `x.sfr` is passed over. A file that does not parse counts when one of its lines starts with `test "`. A file that does not parse or check fails as a whole and none of its tests run. A file or directory under it that cannot be read, and a test file whose path is not valid UTF-8 (its imports could not be found by name), are reported with `SFR-E0024` and make the exit code 3; the other files still run. A file imported by another test file runs its tests in both. A constant that fails when it is computed fails every test of its file, as for one file, and the other files still run. `--skip TEXT` leaves out the tests whose name contains `TEXT` (it may be given more than once; `--filter` applies first, so a test it leaves out is not also counted as skipped), and `--list` prints the names of the tests that would run, as `file: name` for a directory, without checking or running anything; each file must still parse. `--filter` and `--timeout-steps` may each be given once; a second one is a usage error (exit 2).

Each test may take at most 50,000,000 interpreter steps (`--timeout-steps N` to change it, `N` above 0), counted afresh for every test. Every operation is a step, whether it runs in the test, in a function or closure it calls, or in the prelude. An operation that copies a value, and a built-in that builds one, count its size too: one more step for every element, field, map entry, or set value inside it and for every 1,024 bytes of text, so a loop that copies a large array or builds a long string on every turn cannot stay under the limit for hours. Moving a value, lending it with `&` or `&mut`, and reading one element (`xs[i]`) cost only their step; `sort` and `reverse` count one step per element, and a set's `union`, `intersection`, and `difference` one per value of both sets they read, on top of the set they build; `has`, `insert`, `remove`, and `len` do not walk the set and cost only their step. The constants (v0.36) are computed before the count starts. Once a test is past its limit, the next loop that goes round again or function call stops it with `SFR-E0064`; usually it is a loop that never ends. That test fails, pointing at the loop or call (at the program's own call when the prelude was running), and the other tests and files still run. `sarfar run` has no step limit.

`assert(cond)` and `assert_eq(left, right)` are built-ins and work in any code, not only tests. In `main`, a failed one stops the program with `SFR-E0059`.

## Option, Result, and `?` (v0.17)

Every program starts with a prelude (`crates/sarfarc/src/prelude.sfr`) that declares:

```sfr
enum Option[T] {
    Some(value: T),
    None
}

enum Result[T, E] {
    Ok(value: T),
    Err(error: E)
}
```

with the methods `is_some`, `is_none`, and `unwrap_or` on `Option`, and `is_ok`, `is_err`, `unwrap_or`, and `ok` on `Result`. The names `Option` and `Result` are taken (`SFR-E0007`). A program may add methods to them in its own `impl` blocks.

Since v0.70 the prelude also declares two enums without fields for money arithmetic, `Rounding` (`HalfUp`, `HalfEven`, `HalfDown`, `Up`, `Down`, `Floor`, `Ceiling`) and `Leftover` (`Spread`, `First`, `Last`); see "Money". Their names are taken in the same way, and their values are copied, not moved.

`expr?` is a postfix operator. On `Option[T]` or `Result[T, E]` it gives the `T` of a `Some` or `Ok`. On `None` or `Err(e)` it returns that failure from the enclosing function, which must return an `Option`, or a `Result` with the same error type `E` (`SFR-E0049`). In `main`, a failed `?` stops the program with the failure in the message (`SFR-E0050`), which makes `?` a safe way to say "this must work" in a script.

```sfr
total(fields: [string]) -> Result[int, string] {
    mut sum := 0
    for f in fields {
        sum = sum + parse_int(trim(f))?
    }
    return Result.Ok(value: sum)
}
```

A method that takes `self: &T` may be called on a temporary since v0.17: `parse_int(s).is_ok()`. The temporary lives until the call ends. A `&mut self` method, or one that returns a borrow, still needs a named receiver (`SFR-E0032`).

## Maps (v0.19)

```sfr
mut ages := {"ada": 36, "lin": 3}
ages.insert("bob", 9)
echo(ages.get("ada").unwrap_or(0))   (* 36 *)
echo(ages)                           (* {"ada": 36, "bob": 9, "lin": 3} *)
counts: Map[string, int] := {}
```

`Map[K, V]` maps keys of type `int`, `string`, or `date` (v0.73) to values of any type `V` (`SFR-E0008` for other keys). A literal is `{key: value, ...}`, in expression position: at the start of a statement, `{` opens a block. All keys share one type, as do all values. A repeated key keeps its last value. `{}` needs an expected type, such as an annotation (`SFR-E0048`).

| Method | Result | Notes |
| --- | --- | --- |
| `m.insert(k, v)` | `Option[V]` | Adds or replaces; returns the old value. Needs `mut m` (`self: &mut`). |
| `m.remove(k)` | `Option[V]` | Removes and returns the value. Needs `mut m`. |
| `m.get(k)` | `Option[V]` | A copy of the value. |
| `m.has(k)` | `bool` | |
| `m.len()` | `int` | |
| `m.keys()`, `m.values()` | `[K]`, `[V]` | In key order. |

Entries are kept in key order: numbers ascending, strings by Unicode scalar. `echo`, `keys`, and `values` therefore give the same result on every run. A map moves like an array, `==` compares maps entry by entry, and `clone` copies one deeply. There is no `m[k]` indexing; use `get`, which cannot fail. `Map` is a built-in name (`SFR-E0007`).

## Imports (v0.20)

```sfr
import "books.sfr"
import "lib/catalog.sfr"
```

`import "path"` makes the structs, enums, `impl` blocks, and functions of another file part of the program. The path is a plain string, relative to the directory of the file that contains the `import`. Imports may appear in any file, and each file is loaded once however many files import it, so chains, diamonds, and cycles are fine. Every item shares one namespace: the same name in two files is `SFR-E0007`. Only the file you run may have `main`. A missing file, or a `main` in an imported file, is `SFR-E0051`. Errors in an imported file name that file and its own line numbers.

An import must resolve, after `..` and symbolic links, to a file inside the directory of the file you run or one of its subdirectories (`SFR-E0051` otherwise); inside a package (v0.59), the package's root. So checking a program cannot read arbitrary files. Imports are source files read by the compiler, like the file you run, so they do not need `--allow-read`. `import` is a reserved word since v0.20.

## Namespaced imports and `pub` (v0.53)

```sfr
import "geo/shapes.sfr" as shapes
import "land.sfr" as land

area(x: int) -> int {          // the program's own `area`
    return x * x
}

main {
    c: shapes.Circle := shapes.Circle(r: 2.0)
    s := shapes.Shape.Square(side: 1.5)
    echo(shapes.area(&s))      // shapes.sfr's `area`
    p := land.Plot(width: 4, depth: 3)
    echo(land.area(&p))        // land.sfr's `area`
    echo(area(6))
    echo(shapes.PI)
}
```

`import "path" as name` loads the file as a plain import does, with the same path rules, root, and `SFR-E0051`, but reaches its items only through the alias: `shapes.area(c)` calls a function, `shapes.Circle(r: 2)` builds a struct, `shapes.Shape.Square(side: 1)` builds a variant (`shapes.Shape.Empty` for a unit variant), `shapes.PI` reads a constant, and `shapes.Circle.unit()` calls an associated function. In a type, a bound, and an `impl` header the alias is written the same way: `c: shapes.Circle`, `[T: shapes.Area]`, `impl shapes.Area for Square`, `impl Describe for shapes.Circle`. A path has at most the alias and one name; a third part after a type is its variant or associated function, so `shapes.Shape.Square` is never ambiguous. The alias is a name in its own file only. `as` is special only after the path of an `import`, and stays an ordinary name everywhere else.

**Visibility.** An item reached through an alias must be marked `pub`: `pub` goes before a top-level function, struct, enum, trait, or constant (`pub area(...)`, `pub struct Circle`, `pub const PI := 3.14`). Using one that is not `pub` is `SFR-E0077`; a name the file does not declare is `SFR-E0006`. A `pub` struct brings all its fields, an enum all its variants, and a type all its methods and associated functions, wherever the type itself is reachable: fields, variants, and methods have no `pub` of their own, and `pub` before one is `SFR-E0005`, as is `pub` before `main`, a test, or an `impl`. `pub` before an `import` is a re-export (v0.60, below). `pub` is special only at the start of a top-level item and followed on its line by something other than `(` or `[`, so `pub(x: int) -> int` is still a function named `pub` and `pub := 1` a local. A plain `import "file.sfr"` ignores `pub` and keeps exactly its v0.20 meaning; so does the file you run.

**Namespaces.** The file you run, and every file that some file imports without an alias, form the program's one shared namespace, as in v0.20. A file that is only ever imported with an alias has a namespace of its own: two such files may each declare `area`, and so may the program, without `SFR-E0007`. Its items never become bare names elsewhere (`area(c)` in the program is not shapes.sfr's), and two items of one name inside one file are still `SFR-E0007`. Inside such a file, a bare name means a local first, then the file's own items, then the names its import lists bring and the items of the files it imports plainly itself, then the prelude and the built-ins. Since v0.74 it does not mean an item of the program that imports the file: that is `SFR-E0006` (`SFR-E0039` for a type) in the library, so the importing program cannot put a function of its own behind a name the library calls. So a library calls its own helpers without an alias, and a library spread over several files imports its own helper files with aliases (`import "util.sfr" as util`); a plain import inside a library adds that file to the program's shared namespace. One file imported under two aliases, or by two files, is loaded once, and every alias reaches the same items.

**Aliases.** An alias may not be the name of an item its file can use by a bare name (of the shared namespace, the prelude, or, in an aliased file, one of its own), of a built-in function or type (`len`, `Map`, `money`), or `self` / `Self`; it may not name two different files in one file (the same file twice is fine), nor be the name of a local, parameter, closure parameter, loop variable, or pattern binding in its file; and it is not a value by itself (`x := shapes`). Each is `SFR-E0078`. So `alias.name` always means the alias.

**Methods and traits.** An `impl` block is not named, so methods and trait implementations are global, as in v0.20: an `impl` in any loaded file applies wherever its type is used, and a file may write an `impl` for a type or trait of another file through an alias. Coherence is the v0.20 rule: one `impl` of a trait per type, and one method of a name per type, across the whole program (`SFR-E0007` otherwise). Patterns name variants and structs by their declared names (`Square(side)`, `Circle(r)`), because the type of the matched value already says which enum or struct they belong to.

**Names in messages and output.** Diagnostics name an item of an aliased file through its alias (`expected shapes.Circle`), and errors inside such a file point at that file's own lines. A suggested fix for code inside such a file is an edit to that file, where the alias is not a name, so it writes the file's own items by their bare names (`Circle.area(&c)`). When two different files are imported under one alias by different files, the second is shown as `util#2.value`. Printed values use the declared name (`Circle(r: 2.0)`, `Shape.Empty`), so a library's output does not depend on how it was imported. Ownership, borrowing, generics, and static dispatch are unchanged: an aliased item is an ordinary item with a longer name.

## Dependencies (v0.59)

```sfr
import "geo:shapes.sfr" as shapes    // shapes.sfr in the dependency `geo`
import "rooms.sfr"                   // a file of this package, as before
```

Inside a package, a directory with a `sarfar.toml` at or above the file (see `packages.md`), an import path that starts with the name of a dependency the manifest declares and a colon names a file of that dependency, relative to its root: `geo:shapes.sfr`, `geo:lib/shapes.sfr`. The path is still a plain string, so the grammar does not change; what changes is how it is resolved. The name is a dependency name of at least two characters (a letter, then letters, digits, `_`, and `-`), so a Windows drive (`C:\x.sfr`, `C:x.sfr`) and a path with a directory before the colon (`./notes:v2.sfr`) are never read as one. An alias and `pub` work across packages as within one, and every other rule of an import holds.

Inside a package, imports stay inside the package's root rather than the directory of the file you run, and a dependency's files stay inside the dependency's root (`SFR-E0051` otherwise). A `name:` that is not a dependency of the importing file's package, or `name:` in a file outside any package, is `SFR-E0084`; outside a package, an existing file whose name holds a colon (Linux and macOS allow one) is imported by its path as before. A file named on the command line is checked or run as before; only what its imports can reach changes. The formatter keeps the path as written.

## Single names and re-exports (v0.60)

```sfr
import "geo/shapes.sfr" (area, Circle, Shape as Form)
import "kit.sfr" as kit (ring)          // an alias and a list together

main {
    c: Circle := Circle(r: 2.0)
    s := Form.Square(side: 1.5)
    echo(area(&s))
    echo(kit.ring(1.0))
    echo(ring(1.0))
}
```

**Lists.** An import may end with a list of names in parentheses, after the path or after its alias: `import "geo/shapes.sfr" (area, Circle)`. Each listed item of that file becomes a name of the importing file, used bare: `area(&s)`, `Circle(r: 2.0)`, `c: Circle`, `Form.Square(side: 1.5)`, `impl Area for Square`, `[T: Area]`, `dyn Area`, `Circle.unit()`, and the method value `Circle.area`. `name as other` gives it another name in this file; the item keeps its declared name in printed values (`Shape.Empty`). The list has at least one name, may span lines, and may end with a comma; the formatter writes it on one line, in the order written. Only `pub` items can be listed (`SFR-E0077`), and a name the file does not declare or re-export is `SFR-E0006`, whose fix lists the file's `pub` names. A struct brings its fields, an enum its variants, and a type its methods and associated functions, as through an alias. Patterns still name variants and structs by their declared names.

**Namespaces.** A list is not a plain import: a file imported only with lists, or with lists and aliases, has a namespace of its own, as in v0.53, so its other items do not become names elsewhere and may share names with the program's. Messages name its items by its alias, or, when it has none, by its file name without `.sfr` (`expected shapes.Circle`). An item the file's lists bring in is named in that file's messages, types, and hover by the name the file uses (v0.64: `expected Circle`, or `expected Disc` after `(Circle as Disc)`), and so is it in a suggested fix, which is an edit to that file (`impl Disc { ... }`). Listed names are names of the importing file only. In it, a local hides a listed name, as it hides an item. A listed name, or the name after its `as`, must not already be the name of an item the file declares, of another name a list of that file brings in (the same item twice is fine), of an import alias of that file, or of a built-in function or type, `self`, or `Self`; in a file of the shared namespace also not of an item of that namespace declared in another file, or of the prelude. Each is `SFR-E0085`; after a clash with a built-in function or the prelude, the file's uses of the name are not checked further (v0.64), so the clash is the only error. In a file with a namespace of its own, a listed name hides the shared namespace's, as the file's own items do.

**Re-exports.** `pub import "inner.sfr" (area, Circle as Disc)` makes the listed names `pub` items of the importing file as well: a file that imports it with an alias reaches them as `lib.area` and `lib.Disc`, and one that imports it with a list may list them, so a library can offer items it does not declare. Re-exports may chain through several files. A re-export is still the original item (`lib.Disc` and `inner.Circle` are one type). Re-exporting an item that is not `pub` is `SFR-E0077`. `pub` before an import without a list, `pub import "inner.sfr"` or `pub import "inner.sfr" as inner`, is `SFR-E0086`: a whole file or an alias is not re-exported, so `lib.inner.area` is never a path. A name that files re-export from each other in a cycle, without any of them declaring it, is `SFR-E0086` at each re-export. A plain `import "lib.sfr"` makes the library's own items names of the shared namespace, as in v0.20, but not the names its lists bring in, re-exported or not.

`@allow` (v0.52) follows files, not names: a library imported with a list keeps its declarations, and the file you run covers them, as for any import. Dependency imports (v0.59) take lists too, `import "geo:shapes.sfr" (area)`.

## Capabilities (v0.52)

```sfr
@allow(read: "data/")
@allow(write)

main {
    text := read_file("data/in.txt").unwrap_or("")
    echo(write_file("out.txt", text))
}
```

`@allow(read)` and `@allow(write)` declare that the code of this file calls `read_file` or `write_file`; with `: "dir"`, only under that directory of the program. `@allow(env)` (v0.67) declares that it calls `env`; with `: "NAME"`, for that variable only, one name per declaration (`@allow(env: "HOME")`). A declaration is a top-level item, like `import`, and declares one capability: `@allow(read, write)` is `SFR-E0005`, so a file that reads and writes has two lines. `@allow(args)` and `@allow(stdin)` (v0.79) declare that it calls `args` or `read_line`; they take no directory or name (`@allow(args: "x")` is `SFR-E0075`), and only `--strict` requires them (`security.md`). The capability is `read`, `write`, `env`, `args`, or `stdin` (`@allow(net)` and `@allow(filesystem.read)` are `SFR-E0005`), or since v0.76 `reveal`, which grants nothing and marks a file that calls `reveal` (see "Secret values (v0.76)"), or since v0.86 `db_read` or `db_write`, which declare a database the file uses and always take its name (`@allow(db_read: "shop")`; without one, or with one that is no letter followed by letters, digits, and `_`, `SFR-E0075`), and the directory or name is a plain string without interpolation, written relative to the directory of the file you run. `@allow` inside a block is `SFR-E0005`: a declaration speaks for the whole file. Comments may follow a declaration on its line.

`@` starts a top-level item only as `@allow` or (v0.78) `@entry`, and a pattern never starts a top-level item, so `@allow` and the `name @ pattern` bindings of v0.42 never meet. `allow`, `read`, `write`, `env`, `args`, and `stdin` stay ordinary names everywhere else (a function may be called `allow`, a local `read`; a function of your own named `env` is not the built-in). The formatter writes `@allow(read: "data/")`, one per line, in the order written.

A declaration grants nothing. The person who runs the program still grants file access with `--allow-read` and `--allow-write`, the environment with `--allow-env`, and a database with `--allow-db-read` and `--allow-db-write`. What the checker requires of declarations (`SFR-E0075`: every call declared in its own file, the file you run covering its imports' declarations, none unused or redundant, directories inside the program) and what a run does with them (`SFR-E0076` before it starts when a declaration is not granted; a wider grant narrowed to them) is in `docs/security.md`. A program none of whose files declares anything is checked and run as before v0.52; a call of a database is declared in every program.

## Entries (v0.78)

```sfr
@entry
vat(net: money[EUR], rate: decimal) -> money[EUR]
    requires rate >= 0d && rate <= 1d
{
    return mul(net, rate, Rounding.HalfUp)
}
```

`@entry` before a top-level function (on its own line, as the formatter writes it, or on the function's line, before or after `pub`) marks it as one a host may call with its arguments as one JSON object (`sarfar call`, the `sarfar_call` tool; `calling.md`). It is purely additive: a function without it is what it was. `@allow(...)` between the mark and its function is `SFR-E0120`, whose fix says to write the declaration first. `entry` stays an ordinary name everywhere else. On anything but a top-level function, on a method in an `impl`, on a generic function, on one with a `&mut` parameter, or twice, it is `SFR-E0120`; a parameter or a result whose type JSON cannot carry is `SFR-E0114`, and a result that holds a secret `SFR-E0117`. A comment after the mark, or between it and the function, is written above it. A file whose top-level functions include an entry needs no `main`.

## Doc comments

```sfr
/// How a customer pays.
enum Method {
    /// Taken from the account on the due date.
    Debit,
    Transfer
}

struct Payment {
    /// The number the vendor wrote on the invoice.
    invoice: string,
    amount: money[EUR]
}

/// Pays a vendor once. An `invoice` that is paid already is an `Err`.
@entry
pay(payment: Payment, how: Method) -> Result[int, string] {
    return Result.Err(error: "not yet")
}
```

Since v0.94 a `///` line above a declaration is the author's text about it. It is told to whoever uses the declaration without opening the file: an agent that is offered the entry as a tool (`serving.md`), a client that reads the OpenAPI document, a host that lists the entries (`calling.md`), an editor (`editors.md`), and a reviewer (`audit.md`).

**What is one.** A comment of exactly three slashes, on a line of its own, in the unbroken block of comment lines directly above a function, a method of a trait or an `impl`, a trait, a struct, a field, an enum, a variant, or a constant. `////` is an ordinary comment, so a line of slashes stays a line. An empty line ends the block. `//` lines may stand in the block, and are notes for the readers of the source that nobody else is told. For an entry the block may stand above `@entry` or between it and the function, and both are its text. The text is what follows the slashes and one space; `///` alone is an empty line, which begins a paragraph.

**What is not.** Anywhere else, behind code, above an empty line, above `main`, a `test`, an `impl`, an `import`, `@allow`, a clause, a statement, a parameter, or a field of a variant, `///` is the ordinary comment it was before v0.94. It is no error, since programs exist that have one. `sarfar check` warns of it (`SFR-E0145`: nobody is told this text), without a change of the exit code, and `sarfar fmt` writes it as `//`. After formatting, every `///` is told.

**What it means.** Nothing: a program with and without its doc comments is checked and run the same. A rule that has to hold is a `requires`, an `ensures`, or an `invariant`, which is told too and is checked.

**How it is told.** As the author's words, which nothing checks. Text and Markdown (a description, a hover) have it as a quote, under a line that is SARFAR's:

```text
Author's note, not checked by SARFAR:
> Pays a vendor once. An `invoice` that is paid already is an `Err`.
```

Every line of it begins with `> `, so none passes for the server's words, a contract, or the line that says what a call can do. In JSON it is a field of its own, `author_note`, without the heading. Of Markdown only code in single backticks and lists of `- ` work. Everything else is shown as the characters it is written with, a heading, a table, `**`, an HTML tag, `&#x202e;`, or the word behind `~~~`: a person who sees the text in a viewer reads all that a model reads. An address (`http://...`, `www...`, `a@b.example`, `b.example`) stands as code, since most viewers make a link of it anywhere else. A character that a reader does not see, or that turns the direction of a line, is told as its number, `\u{202e}`, with a warning. A gap of more than 40 spaces, or of more than one empty line, is told as that much, and a sixth mark over one letter as its number: there is no room to put something where nobody looks. At most 2,000 characters are told, and of a longer text its beginning, which the heading then says, with a warning: a tool's description is read by a model in every conversation that has the tool.

A name in backticks that the program does not have is not checked. The files of this repository have 2,243 names in backticks in comments above functions; 7 of them are not in their file, and all 7 are right.

`sarfar fmt` keeps a doc comment where it is and writes one space after the slashes; it does not break or join its lines. No comment is lost, wherever it stands; one inside a construct that is written on one line goes above it.

## Nesting limit

Expressions, blocks, `else if` chains, operator and postfix chains, string interpolations, and nested patterns (since v0.37) may nest up to 1000 levels (`sarfarc::MAX_NESTING`). Deeper input is `SFR-E0046`. The limit counts conservatively, so a struct literal inside an array inside a struct literal uses more than one level per step. The compiler runs on its own thread with a large stack, so code inside the limit never depends on the caller's stack size.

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

Top-level items are structs, enums, traits, `impl` blocks, functions, imports, tests (v0.24), constants (v0.36), `@allow` declarations (v0.52), and exactly one `main` block, which `sarfar test` does not require, nor, for a file that declares `test` blocks (v0.47), `sarfar check`. Functions, structs, enums, traits, and constants may be marked `pub` (v0.53), and so may an import with a list, a re-export (v0.60). Functions may be declared before or after `main`. A non-generic function is also a value of a function type (v0.25). `main` does not take parameters and does not return a value. `return` is only legal inside a function, and every path through a function must return.

Type rules for this grammar are in `docs/types.md`. The checker is a separate pass from parsing and from execution.

## Borrows

`&` is a separate token from `&&`. Write `&mut x`, with a space, for a mutable borrow. `&&x` is the `&&` operator followed by `x`, not two borrows.

The grammar accepts `&T` in any type position and `&expr` in any unary position, so that a misplaced borrow gets a precise diagnostic instead of a parse error. The type checker then enforces where they may appear:

- `&T` and `&mut T` are only the whole type of a function parameter, return type, or local (`SFR-E0031`).
- `&place` and `&mut place` are only a direct call argument, the source of a `for` loop, the initializer of a local, or the value of `return` in a function that returns a borrow, where a place is a name followed by zero or more indexes and fields, such as `xs`, `xs[i]`, `grid[r][c]`, `p.x`, or `shape.corners[0]` (`SFR-E0032`).

```sfr
total(xs: &[int]) -> int { ... }
echo(total(&nums))
for x in &nums { ... }
```

Since v0.72 some borrows need not be written: a place passed where a parameter is `&T` is lent, and `for x in xs` over a borrow loops over the borrow; and a built-in that only reads its arguments takes `&place` for any of them. `&mut` is always written where a value is first lent to be changed; since v0.81 a name that already is a `&mut` borrow (a `&mut` parameter, a borrow local, the variable of a loop over `&mut`) is passed on to a built-in as it is, `push(rows, v)`. See "Less friction where it protects nothing (v0.72)".

The rules for what a borrow allows are in `docs/memory-safety.md`.

## Types and operators

| Type | Values |
| --- | --- |
| `int` | Signed 64-bit integer, from `-9223372036854775808` to `9223372036854775807` |
| `float` | A 64-bit binary floating-point number (IEEE 754 double) that is always finite (v0.26) |
| `decimal` | An exact base-10 number with up to 18 places after the point (v0.30) |
| `money` | An exact amount in one currency of a fixed table (v0.46) |
| `date` | A calendar day, 0001-01-01 to 9999-12-31 (v0.73) |
| `string` | A sequence of Unicode scalars |
| `bool` | `true` or `false` |
| `[T]` | A homogeneous array of `T` |
| `range` | The `int`s of `a..b` or `a..=b`, counted by a step (v0.58) |
| `Name` | A declared struct (v0.12) or enum (v0.13) |
| `fn(T) -> U` | A function value: a declared function or a closure (v0.25) |

Precedence, tightest first:

| Operators | Associativity | Result |
| --- | --- | --- |
| unary `-` `!` | — | `int`, `float`, or `bool` |
| `*` `/` `%` | left | `int` or `float` |
| `+` `-` | left | `int`, `float`, or `string` (`+` only) |
| `..` `..=` | none (one per range, v0.58) | `range` |
| `<` `<=` `>` `>=` | left | `bool` |
| `==` `!=` | left | `bool` |
| `&&` | left | `bool` |
| `||` | left | `bool` |

`&&` and `||` evaluate the right operand only when the left does not decide the result. Comparisons do not chain: `1 < 2 < 3` is parsed as `(1 < 2) < 3` and rejected by the type checker.

Ordered comparison accepts two `int`s, two `float`s, or two `string`s, and two `decimal`s, two `money` values in one currency, or two `date`s (v0.73, calendar order). String order is the order of their Unicode scalars. `==` and `!=` accept two values of the same type, including arrays.

Integer division truncates toward zero. The sign of `%` follows the dividend, so `-5 / 2` is `-2` and `-5 % 2` is `-1`. Division by zero, remainder by zero, and any operation that does not fit in `int` are runtime errors. They do not wrap.

### Decimals (v0.30)

A `decimal` literal is digits, optionally `.` and more digits, then `d`: `19.99d`, `0.085d`, `5d`. It has at most 18 places after the point and about 38 digits in all (`SFR-E0004` otherwise), and no exponent. A `decimal` is exact: `0.1d + 0.2d == 0.3d`.

A value keeps the places it was written with, and `echo` shows them all without the `d`: `4.50d` prints `4.50`. `+` and `-` keep the larger number of places, `*` adds them (`19.99d * 3d` is `59.97`, `1.5d * 1.5d` is `2.25`), and `%` is exact with the sign of the dividend. `==` and `<` compare values, so `1.50d == 1.5d`. A result that does not fit is `SFR-E0020`, and dividing by zero is `SFR-E0019`.

**Division says how it rounds (v0.71).** No `decimal` operation loses a digit unless the source says how. Two calls round without a `Rounding` in the call: `round_to(d, places)` and `to_fixed(d, places)` round half away from zero, as their documentation says, and keep that two-argument form for the programs that use it; `round_to(d, places, r)` and `to_fixed(d, places, r)` name another rounding. Everything else that drops digits takes the `Rounding` as an argument. `a / b` compiles only when the checker can see that the quotient is exact: the divisor is a decimal literal, `-` before one, or a constant whose value is one, that is not zero and whose digits, read as a whole number, have no prime factor but 2 and 5, such as `100d`, `1000d`, `4d`, `8d`, `0.5d`, `2.5d`, or `0.25d`. Such a quotient always ends, and it is written without trailing zeros: `1d / 4d` is `0.25`, `rate / 100d` a percentage as a fraction. Every other `/` of two decimals, by `3d`, `1200d`, `0.3d`, a variable, or a call, is `SFR-E0099`; a chain such as `a / b / c` or `a / b * c` is one diagnostic, whose fix divides the product of the factors by the product of the divisors, `div(a, b * c, 18, r)`, so it rounds once. The fix names the two replacements: `prorate(m, a, b, r)` when the quotient goes on to multiply money, and `div(a, b, places, r)`, the exact quotient rounded once to `places` (0 to 18) places as the `Rounding` `r` says, with exactly that many places: `div(2d, 3d, 4, Rounding.HalfUp)` is `0.6667`, and `div(2d, 3d, 18, Rounding.HalfUp)` is `0.666666666666666667`, what `2d / 3d` gave before v0.71. A result of `*` or of an accepted `/` that would need more than 18 places stops the program with `SFR-E0100` instead of rounding: `0.000000000000000001d / 4d` and `0.0000000001d * 0.0000000003d` both do; places past the 18th that are zeros are dropped, since that is exact. `int / int` still truncates toward zero.

A `decimal` never mixes with an `int` or a `float` (`SFR-E0008`). Convert with `to_decimal(n)` from an `int`, `to_int(d)` (toward zero), `to_int(d, r)` (v0.71: to a whole number as the `Rounding` `r` says, `to_int(2.5d, Rounding.HalfEven)` is `2`), or `to_float(d)` (the nearest float). There is no conversion from `float` to `decimal`, because the float is already inexact: write a decimal literal, or `parse_decimal` some text. `round_to(d, places)` rounds half away from zero, or pads with zeros, to exactly `places` (0 to 18) places; `round_to(d, places, r)` (v0.70) rounds as the `Rounding` `r` says, such as `Rounding.HalfEven` or `Rounding.Down` (see "Money"). `sign(d)` is `-1`, `0`, or `1`. `abs`, `min`, `max`, and `sort` take decimals. A map key cannot be a `decimal`. `decimal` is a reserved word since v0.30.

### Money (v0.46, rounding named since v0.70)

```sfr
main {
    price := money(19.99d, "USD")
    total := price * 3 + money(5d, "USD")
    echo(total)                                           (* USD 64.97 *)
    echo(mul(total, 0.085d, Rounding.HalfUp))             (* USD 5.52: 5.52245 rounded once *)
    echo(div(total, 3, Rounding.HalfUp))                  (* USD 21.66 *)
    echo(split(total, 3, Leftover.Spread))                (* [USD 21.66, USD 21.66, USD 21.65] *)
    echo(split(total, 3, Leftover.Last))                  (* [USD 21.65, USD 21.65, USD 21.67] *)
    echo(allocate(total, [1, 2]))                         (* [USD 21.66, USD 43.31] *)
    echo(prorate(total, 15, 31, Rounding.HalfUp))         (* USD 31.44 *)
    echo(ratio(price, total, 4, Rounding.HalfUp))         (* 0.3077 *)
    echo(convert(price, "EUR", 0.92d, Rounding.HalfUp))   (* EUR 18.39 *)
    echo(convert_div(price, "EUR", 1.0850d, Rounding.HalfUp))   (* EUR 18.42 *)
}
```

`money` is an exact amount and a currency. `money(amount, code)` builds one from a `decimal` and a currency code from the table below. The amount keeps exactly the currency's places, so `money(5d, "USD")` is `USD 5.00` and `money(500d, "JPY")` is `JPY 500`. An unknown code (`"XYZ"`, or `"usd"`: codes are upper case) or an amount finer than the currency's minor unit (`money(19.999d, "USD")`, `money(0.5d, "JPY")`) stops the program with `SFR-E0071`: money is never rounded on its own. Trailing zeros are fine (`money(5.000d, "USD")`). When the amount comes from a computation, the three-argument form says how to round it (v0.70): `money(19.999d, "USD", Rounding.HalfUp)` is `USD 20.00`. `parse_money("USD 19.99")` reads the printed form, a code, one space, and an amount as `parse_decimal` reads it, and returns `Result[money, string]`: use it for text from outside the program, where a bad code is not a bug. A program that has a code and an amount apart can call `parse_money("{code} {amount}")`.

`amount(m)` is the amount as a `decimal`, with the currency's places, and `currency(m)` is the code. `echo`, interpolation, and `to_string` write the code, a space, and every place: `USD 19.99`, `USD -5.00`, `JPY 500`, `KWD 1.250`. Since v0.70 no arithmetic needs `amount(m)`: a program that takes the number out, calculates, and wraps it again with `money(..., "EUR")` has thrown away the currency check below.

**Nothing rounds silently (v0.70).** Every operation that can leave part of a minor unit takes a `Rounding`, and `split` takes a `Leftover`. Both are enums of the prelude, declared before every program and reserved like `Option` (`SFR-E0007` for a struct or enum of your own with either name). Their values are copied, like a `bool`, so one can be kept in a local, a field, or a constant and passed any number of times.

| `Rounding` | Rounds | `2.5`, `3.5`, `-2.5`, `2.4`, `-2.6` become |
| --- | --- | --- |
| `Rounding.HalfUp` | to the nearest, a tie away from zero: the commercial rule | `3`, `4`, `-3`, `2`, `-3` |
| `Rounding.HalfEven` | to the nearest, a tie to the even neighbor: banker's rounding | `2`, `4`, `-2`, `2`, `-3` |
| `Rounding.HalfDown` | to the nearest, a tie toward zero | `2`, `3`, `-2`, `2`, `-3` |
| `Rounding.Up` | away from zero | `3`, `4`, `-3`, `3`, `-3` |
| `Rounding.Down` | toward zero | `2`, `3`, `-2`, `2`, `-2` |
| `Rounding.Floor` | toward negative infinity | `2`, `3`, `-3`, `2`, `-3` |
| `Rounding.Ceiling` | toward positive infinity | `3`, `4`, `-2`, `3`, `-2` |

The names and meanings are those of Python's `decimal` module (`ROUND_HALF_UP` and so on). `Leftover.Spread`, `Leftover.First`, and `Leftover.Last` are described under "Splitting".

Operators, all exact:

**The currency in the type (v0.75).** `money[EUR]` is the type of an amount that is always in euros: after `money`, the brackets hold one code of the table below, which is not a type name (`SFR-E0071` for an unknown code, with the near ones in its fix). `money(d, "EUR")` with a literal code is a `money[EUR]`, and every built-in below keeps the code of its amount; `convert` and `convert_div` with a literal target have the target's. Two amounts whose types name different currencies do not compile (`SFR-E0107`); plain `money` that enters a `money[EUR]` place is checked there while the program runs (`SFR-E0108`); a `money[EUR]` goes anywhere a `money` goes. `types.md`, "The currency in the type", has the rules and says which of the two to write. This adds a form to the type syntax and changes none: `money` without brackets means what it did, and `name[...]` already was how a type takes arguments.

- `+` and `-` take two `money` values, and `-m` negates one.
- `*` takes `money` and an `int`, in either order: `price * qty`, `qty * price`.
- `money * decimal` and `decimal * money` are `SFR-E0097` since v0.70. Until v0.69 they rounded half to even without saying so. The fix is the same product as a call: `mul(price, 0.085d, Rounding.HalfUp)`; write `Rounding.HalfEven` to keep what `*` did.
- `money * money`, a number added to money (`m + 1d`), `/`, and `%` are `SFR-E0008`. The fix names the function below that does what was meant.
- Two currencies meeting in `+`, `-`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `min`, `max`, `sort`, `contains`, `assert_eq`, `ratio`, the `part` and `whole` of `prorate`, or the `money` weights of `allocate` stop the program with `SFR-E0070`. The currency of plain `money` is part of the value, not of the type, so this is a run-time check; since v0.75 two amounts whose types name their currencies, `money[EUR]` and `money[USD]`, are refused before the run instead (`SFR-E0107`). `==` on arrays, tuples, structs, and maps compares their parts first to last and stops at the first that differs, so it reports `SFR-E0070` only when no earlier part differs. Nothing is converted on its own.

Arithmetic that rounds (v0.70). Each forms the exact product or quotient first and rounds it once, to the minor unit of the result's currency, the way the call says:

- `mul(m, by, r)` is `m` times `by`, a `decimal` or an `int`: `mul(money(2.50d, "EUR"), 0.19d, Rounding.HalfUp)` is `EUR 0.48` (0.475 is a tie), and `EUR 0.47` with `Rounding.Down`.
- `div(m, by, r)` is `m` divided by `by`, a `decimal` or an `int`: `div(money(10d, "EUR"), 3, Rounding.HalfUp)` is `EUR 3.33`, and `div(money(119d, "EUR"), 1.19d, Rounding.HalfUp)` is `EUR 100.00`. The quotient is exact before it is rounded, not a `decimal` quotient of 18 places rounded again: `div(money(1d, "EUR"), 8.000000000000000001d, Rounding.HalfUp)` is `EUR 0.12`, where `round_to(div(amount(m), 8.000000000000000001d, 18, Rounding.HalfUp), 2)`, the quotient of 18 places that `/` gave before v0.71 rounded again, is `0.13`. `div(a, b, places, r)` of two decimals (v0.71) is the same call for numbers: see "Decimals". A `by` of zero stops the program with `SFR-E0019`.
- `prorate(m, part, whole, r)` is `m * part / whole`: a share of an amount. `part` and `whole` are two `int`s (`prorate(rent, 15, 31, r)` for 15 of 31 days, `prorate(m, 19, 100, r)` for 19 %), two `decimal`s, or two `money` values in one currency, which need not be the currency of `m` (`SFR-E0070` when they differ from each other). A `whole` of zero is `SFR-E0019`.
- `ratio(a, b, places, r)` is `a / b` as a `decimal`, for two amounts in one currency (`SFR-E0070` otherwise), the exact quotient rounded once to `places` (0 to 18) places as `r` says (v0.71): `ratio(money(1d, "EUR"), money(3d, "EUR"), 4, Rounding.HalfUp)` is `0.3333`. A `b` of zero is `SFR-E0019`. A percentage rounds once too: `ratio(vat * 100, net, 2, Rounding.HalfUp)`. Until v0.70 `ratio(a, b)` rounded to 18 places, half away from zero, without saying so; it is now `SFR-E0098`, whose fix is `ratio(a, b, 18, Rounding.HalfUp)`.
- `convert(m, to, rate, r)` gives `rate` units of the currency `to` for each unit of `m`, rounded to `to`'s minor unit: `convert(money(100d, "USD"), "JPY", 151.235d, Rounding.HalfUp)` is `JPY 15124`. The rate is a `decimal` above zero (`SFR-E0047` otherwise), and an unknown `to` is `SFR-E0071`. SARFAR has no exchange rates of its own: the program supplies the rate.
- `convert_div(m, to, rate, r)` is the other direction: `m` divided by `rate`, in the currency `to`, where `rate` is how many units of `m`'s currency one unit of `to` costs. A rate is quoted one way, "1 EUR = 1.0850 USD"; euros become dollars with `convert(eur, "USD", 1.0850d, r)` and dollars become euros with `convert_div(usd, "EUR", 1.0850d, r)`, so `convert_div(money(100d, "USD"), "EUR", 1.0850d, Rounding.HalfUp)` is `EUR 92.17`. The quotient is exact before its one rounding to `to`'s minor unit, whatever the minor units of the two currencies; `convert(usd, "EUR", div(1d, 1.0850d, 18, Rounding.HalfUp), r)` would multiply by a rate already rounded to 18 places (and `1d / 1.0850d` is `SFR-E0099`). The rate, the code, and the `Rounding` follow the rules of `convert`.
- `round_to(m, places, r)` rounds money to a coarser unit than its currency's: `round_to(money(12.50d, "EUR"), 0, Rounding.HalfUp)` is whole euros, `EUR 13.00`, still written with every place. `places` is from 0 to the currency's own (`SFR-E0047` otherwise).
- `money(d, code, r)` rounds the `decimal` `d` into the currency, as above.
- `sign(m)` is `-1`, `0`, or `1` as an `int`, also for a `decimal` or an `int`: `sign(balance) < 0` instead of `amount(balance) < 0d`.

A call that leaves out the `Rounding`, `mul(m, d)`, `convert(m, to, rate)`, or `convert_div(m, to, rate)`, is `SFR-E0098`; so are `round_to(m, places)` and `split(m, n)` on money, and since v0.71 `ratio(a, b)` and `div(a, b)` of two decimals without their places and rounding. The fix is the call with what is missing added.

Splitting. The parts always add up exactly to `m`:

- `split(m, n, leftover)` gives `n` parts (1 to 1,000,000, else `SFR-E0047`). Every part starts as `m / n` rounded toward zero to the minor unit, which leaves fewer than `n` minor units over, with the sign of `m`. `Leftover.Spread` gives them one each to the first parts, `Leftover.First` gives them all to the first part, and `Leftover.Last` all to the last. For `money(10d, "EUR")` and 6 parts, 4 cents are left over: `Spread` is `[EUR 1.67, EUR 1.67, EUR 1.67, EUR 1.67, EUR 1.66, EUR 1.66]`, `First` is `[EUR 1.70, EUR 1.66, EUR 1.66, EUR 1.66, EUR 1.66, EUR 1.66]`, and `Last` ends in `EUR 1.70`. For `money(-0.05d, "USD")` and 3 parts, `Spread` is `[USD -0.02, USD -0.02, USD -0.01]`. `split(m, n)` without a `Leftover` is `SFR-E0098`; until v0.69 it meant `Leftover.Spread`. `split(s, sep)` of a string is unchanged.
- `allocate(m, weights)` gives one part per weight, in proportion, by the **largest-remainder method**: each part gets the whole minor units of its exact share, and the units left over go one each to the parts whose shares had the largest remainders, the earlier part first on a tie. `allocate(money(1d, "USD"), [1, 2])` is `[USD 0.33, USD 0.67]`. The weights are an `[int]`, or since v0.70 a `[decimal]` (`[0.7d, 0.3d]`, `[33.3d, 33.3d, 33.4d]`) or a `[money]` in one currency, which need not be the currency of `m` (`allocate(shipping, [line_a, line_b])`); only their proportions count, and the shares are computed exactly, so `[0.5d, 1d]` gives the parts of `[1, 2]`. A weight of zero gets nothing. No weights, a negative weight, or only zeros is `SFR-E0047`. A negative amount is allocated as its absolute value and every part negated.

`abs`, `min`, `max`, and `sort` take money. A result that does not fit (about 38 digits of minor units) is `SFR-E0020`; so is the exact product that `mul`, `div`, `prorate`, `convert`, or `convert_div` forms before its one rounding, which has the same room, so an amount times a `decimal` of 18 places stops the program once the two have about 38 digits together. Nothing wraps. Money is copied like a `decimal`. It is not a map key, and it cannot be matched with `match` (use `if`). It can implement a trait, like `int` (v0.29): `impl Label for money { ... }`. `money` is a built-in type name, not a reserved word: a local may be called `money`, but a struct, enum, trait, or constant may not (`SFR-E0007`). A constant cannot hold money, since building one is a call (`SFR-E0062`); a constant rate such as `const RATE := 0.92d`, or a constant rounding such as `const VAT_ROUNDING := Rounding.HalfUp`, is fine. For the same reason a struct field's default (v0.41) cannot be money (`SFR-E0041`); give the field a `decimal` default and build the money where it is used. A `Set` (v0.38) cannot hold money (`SFR-E0008`). Under a step limit (v0.40), `split` and `allocate` count a step for each part they make.

`mul`, `div`, `prorate`, `ratio`, `sign`, and `convert_div` are built-ins, so a function of your own with one of these names takes its place, and a local, a parameter, a field, or a method may have the name; an import list cannot bring in a function with the name of a built-in (`SFR-E0085`, whose fix is `sign as sign_` or an alias).

The currency table is fixed and part of SARFAR. It was written from ISO 4217; it is not live ISO data, so a currency that is added or changes needs a new SARFAR release.

| Code | Places | Currency |
| --- | --- | --- |
| `AED` | 2 | UAE dirham |
| `AUD` | 2 | Australian dollar |
| `BHD` | 3 | Bahraini dinar |
| `BRL` | 2 | Brazilian real |
| `CAD` | 2 | Canadian dollar |
| `CHF` | 2 | Swiss franc |
| `CNY` | 2 | Chinese yuan |
| `CZK` | 2 | Czech koruna |
| `DKK` | 2 | Danish krone |
| `EGP` | 2 | Egyptian pound |
| `EUR` | 2 | Euro |
| `GBP` | 2 | Pound sterling |
| `HKD` | 2 | Hong Kong dollar |
| `ILS` | 2 | Israeli new shekel |
| `INR` | 2 | Indian rupee |
| `JOD` | 3 | Jordanian dinar |
| `JPY` | 0 | Japanese yen |
| `KRW` | 0 | South Korean won |
| `KWD` | 3 | Kuwaiti dinar |
| `MAD` | 2 | Moroccan dirham |
| `MXN` | 2 | Mexican peso |
| `NOK` | 2 | Norwegian krone |
| `NZD` | 2 | New Zealand dollar |
| `OMR` | 3 | Omani rial |
| `PLN` | 2 | Polish zloty |
| `QAR` | 2 | Qatari riyal |
| `SAR` | 2 | Saudi riyal |
| `SEK` | 2 | Swedish krona |
| `SGD` | 2 | Singapore dollar |
| `TND` | 3 | Tunisian dinar |
| `TRY` | 2 | Turkish lira |
| `USD` | 2 | US dollar |
| `ZAR` | 2 | South African rand |

### Dates (v0.73)

```sfr
main {
    due := add_months(date(2026, 1, 31), 1, MonthEnd.Clamp)
    paid := date(2026, 3, 2)
    echo(due)
    echo(days_between(due, paid))
    echo(day_count(date(2007, 2, 28), date(2007, 8, 31), DayCount.Thirty360BondBasis))
}
```

prints `2026-02-28`, `2`, and `183`.

A `date` is a day of the proleptic Gregorian calendar (the calendar of today, taken back before 1582), from 0001-01-01 to 9999-12-31, the range of Python's `datetime.date`. It is copied like an `int`. `date` is a built-in type name like `money`, not a reserved word: a struct, enum, trait, constant, or type parameter named `date` is `SFR-E0007`, while a local, a parameter, a field, or a function of your own named `date` keeps working as with every built-in (a field `date: string` and a function `date()` of your own are fine).

**Making one.** `date(year, month, day)` takes three `int`s. A day the calendar does not have stops the program with `SFR-E0103`, like `money` with a bad amount: `date(2026, 2, 29)` stops, `date(2024, 2, 29)` is a date, and so are 29 February 2000 but not 1900 or 2100. Written with three literal numbers, an impossible date is reported before the program runs. `parse_date(s)` returns a `Result[date, string]`: `Ok` only for exactly `YYYY-MM-DD`, four digits, `-`, two digits, `-`, two digits, with no space or sign, that names a day of the calendar; the `Err` says why (`` `2026-02-29` is not a date: February 2026 has 28 days ``). There is no `today()` and no clock: a program gives the same output for the same input, and reading the time would be a capability (see `security.md`). Pass the date in, as an argument or input.

**Printing.** `echo(d)`, `to_string(d)`, and `"{d}"` write ISO 8601, `2026-12-15`, with a four-digit year (`0033-02-03`), inside arrays, structs, and maps too.

**Comparing.** `==`, `!=`, `<`, `<=`, `>`, and `>=` compare two dates in calendar order. `min(a, b)` and `max(a, b)` are the earlier and the later; `sort` sorts a `[date]`; a `date` is a map key (`Map[date, money]`) and a set value (`Set[date]`), kept in calendar order.

**Reading.** `year(d)`, `month(d)` (1 to 12), `day(d)` (1 to 31), `weekday(d)` (1 for Monday to 7 for Sunday, as ISO 8601 and Python's `isoweekday()` number them), `day_of_year(d)` (1 for 1 January), and `days_in_month(d)` (28 to 31) are `int`s; `is_leap_year(y)` takes an `int` year from 1 to 9999 (`SFR-E0103` otherwise) and is a leap year of the Gregorian calendar, divisible by 4 and not by 100 unless by 400; `start_of_month(d)` and `end_of_month(d)` are the first and the last day of `d`'s month.

**Arithmetic.** A date is not a number, so `+`, `-`, `*`, `/`, and `%` on one are `SFR-E0104`, whose fix is the call to write: `paid - due` is `days_between(due, paid)`, `due + 30` is `add_days(due, 30)`, and `due - 7` is `add_days(due, -7)`. Each convention that could go two ways is an argument of the call:

| Call | Result | Rule |
| --- | --- | --- |
| `days_between(a, b)` | `int` | The calendar days from `a` to `b`: `b` minus `a`, negative when `b` is earlier. 2026-01-31 to 2026-03-02 is 30. |
| `add_days(d, n)` | `date` | `n` calendar days later, earlier for a negative `n`. |
| `add_months(d, n, rule)` | `date` | `n` months later (earlier for a negative `n`) on the same day of the month. When that month is too short, `rule` decides: `MonthEnd.Clamp` takes its last day (2026-01-31 plus one month is 2026-02-28, and 2024-01-31 plus one month 2024-02-29), and `MonthEnd.Reject` stops the program with `SFR-E0103`. |
| `add_years(d, n, rule)` | `date` | `add_months(d, 12 * n, rule)`: 2024-02-29 plus one year is 2025-02-28 with `MonthEnd.Clamp` and stops with `MonthEnd.Reject`. |
| `months_between(a, b, rule)` | `int` | The whole months from `a` to `b`. With `MonthEnd.Clamp`, the largest `n` for which `add_months(a, n, MonthEnd.Clamp)` is not after `b`, so `months_between(a, add_months(a, n, MonthEnd.Clamp), MonthEnd.Clamp)` is `n` for every `n >= 0`: 2026-01-31 to 2026-02-28 is 1, as Python's `dateutil.relativedelta` counts it. With `MonthEnd.Reject`, a month counts only when `b`'s day of the month reaches `a`'s, never moved to a month end: 2026-01-31 to 2026-02-28 is 0. 2026-01-15 to 2026-02-15 is 1 and to 2026-02-14 is 0 under both. When `b` is earlier the count is the same with a minus sign, so `months_between(a, b, rule) == -months_between(b, a, rule)`. Leaving `rule` out is `SFR-E0098`. |
| `day_count(a, b, convention)` | `int` | The days of an interest period from `a` to `b` under a `DayCount`; `b` before `a` is `SFR-E0103`. It returns days, never a fraction of a year: the divisor of the fraction, 360 or 365 (Actual/360, Actual/365 Fixed, 30/360), is the caller's, and `prorate` takes it exactly, as in the interest example below. |

Like every built-in that takes a value first (v0.72), the date built-ins can be written as methods of the date: `d.year()`, `due.add_days(30)`, `start.days_between(end)`, `d.add_months(1, MonthEnd.Clamp)`, with the same arguments and the same `SFR-E0098` when the rule is left out. A date has no fields, so `d.year` without parentheses is `SFR-E0040`, whose fix names both `d.year()` and `year(d)`.

The conventions of `day_count`, from the ISDA 2006 Definitions, section 4.16, and for `Thirty360US` the SIA's *Standard Securities Calculation Methods* (1993), where the count is `360 * (Y2 - Y1) + 30 * (M2 - M1) + (D2 - D1)` for the dates `Y1-M1-D1` and `Y2-M2-D2` after the changes below:

| `DayCount` | ISDA name | Changes to the days |
| --- | --- | --- |
| `Actual` | Actual | None: the calendar days, `days_between(a, b)`. |
| `Thirty360European` | 30E/360, Eurobond Basis, 4.16(g) | A `D1` of 31 is 30; a `D2` of 31 is 30. |
| `Thirty360BondBasis` | 30/360, 360/360, Bond Basis, 4.16(f) | A `D1` of 31 is 30; a `D2` of 31 is 30 when `D1` is (then) 30. No rule for the end of February. |
| `Thirty360US` | 30/360 US of the SIA (also "30U/360") | In this order: when `D1` and `D2` are both the last day of February, `D2` is 30; when `D1` is the last day of February, `D1` is 30; a `D2` of 31 is 30 when `D1` is (then) 30 or 31; a `D1` of 31 is 30. The February rules are applied always, as by the "EOM" form of the convention. |

So 2007-02-28 to 2007-08-31 is 184 days `Actual`, 182 `Thirty360European`, 183 `Thirty360BondBasis`, and 180 `Thirty360US`; 2023-02-28 to 2024-02-29 is 360 under `Thirty360US` and 361 under the other two, and 2007-02-28 to 2007-03-31 is 30, 32, and 33. Excel's `DAYS360(start, end, FALSE)` is not the reference for any of them: Microsoft documents its US method as moving an end date that is the last day of *any* month, which by that wording gives 46 for 2007-01-15 to 2007-02-28 where `Thirty360US` gives 43, and spreadsheets are known to differ from the SIA at the end of February, so check a figure taken from a spreadsheet against the rules above. Before v0.73 was released, `Thirty360US` named the Bond Basis rule; it is now `Thirty360BondBasis`.

Interest for a period is the principal times the rate times the days over the divisor. `day_count` returns days; the divisor, 360 or 365, is the caller's, and `prorate` divides exactly and rounds once:

```sfr
interest(principal: money, start: date, end: date, convention: DayCount, divisor: int) -> money {
    days := day_count(start, end, convention)
    return prorate(principal, 5 * days, 100 * divisor, Rounding.HalfUp)
}

main {
    p := money(1000000d, "USD")
    start := date(2026, 1, 15)
    end := date(2026, 7, 15)
    echo(interest(p, start, end, DayCount.Actual, 360))
    echo(interest(p, start, end, DayCount.Actual, 365))
    echo(interest(p, start, end, DayCount.Thirty360European, 360))
}
```

prints 5% of USD 1,000,000.00 for 181 actual days over 360 (Actual/360), `USD 25138.89`; over 365 (Actual/365 Fixed), `USD 24794.52`; and for 180 days over 360 (30E/360), `USD 25000.00`.

**Schedules.** Compute each date of a schedule from the start date, `add_months(start, k, MonthEnd.Clamp)`, never by adding one month to the previous date. From 2026-01-31, chaining gives 2026-02-28, 2026-03-28, 2026-04-28, because the clamped 28th is carried on, while computing from the start date gives 2026-02-28, 2026-03-31, 2026-04-30.

`MonthEnd` and `DayCount` are enums of the prelude, reserved like `Rounding` and copied like a `bool`; leaving the rule out of `add_months`, `add_years`, `months_between`, or `day_count` is `SFR-E0098`, whose fix is the call with `MonthEnd.Clamp` or `DayCount.Actual` added and the other choices named, and a bare `Clamp` is `SFR-E0006` with `MonthEnd.Clamp` as its fix.

**Stopping.** A result before 0001-01-01 or after 9999-12-31, from any call, is `SFR-E0103`, never a wrapped date. There are no times of day, time zones, or durations as a type, and no holidays or business-day calendars: a business-day rule is code the program writes, with `weekday(d)` and a set of holiday dates it is given.

### Floats (v0.26)

A `float` literal has a `.` with digits on both sides (`1.5`, `0.25`), an exponent (`2e10`, `1E-3`), or both (`2.5e-3`). `1.` and `.5` are not floats, and a literal too large to be finite is `SFR-E0004`. A literal is never negative: `-1.5` negates `1.5`.

Arithmetic takes two `int`s or two `float`s, never one of each (`SFR-E0008`): the left operand decides, and `1 + 2.0` is an error whose suggested fix is `to_float(1)`. `to_float(n)` and `to_int(x)` convert explicitly, `to_int` dropping the fraction. `%` on floats keeps the sign of the dividend, like on `int`s.

A `float` is always finite. Dividing by zero (`/` or `%`) is `SFR-E0019`, a result too large to represent is `SFR-E0020`, and a result that would not be a number (`sqrt(-1.0)`, `pow(-8.0, 0.5)`) is `SFR-E0047`. So there is no infinity and no NaN: `==` is exact and reflexive, `<` is a total order, and `sort` works on `[float]`. `-0.0 == 0.0`. Floats are binary, so `0.1 + 0.2 == 0.3` is `false`; compare with a tolerance, or use `to_fixed` to show a rounded value (see "Formatting numbers and text (v0.61)").

`echo`, interpolation, and `to_string` write the shortest text that reads back as the same float, always with a `.` or an exponent: `1.0`, `0.1`, `0.30000000000000004`, `1e20`, `1.5e-7`. The formatter writes literals the same way, so `1.50` becomes `1.5` and `1e3` becomes `1000.0`. Floats are copied like `int`s. A map key cannot be a `float`. `float` is a reserved word since v0.26.

## Statements that run

`echo(expr)` writes the value and then a newline. A string is written as its contents. An array is written as `[elem, elem]`, and a struct as `Name(field: value, ...)`. String elements and string fields inside them are quoted. A call used as a statement runs the call and discards the returned value, unless that is a `Result`: since v0.92 a `Result` that nothing looks at is `SFR-E0139`, as is a statement that is a value and does nothing, such as `x == 4` or a line that begins with `-`.

`repeat n { ... }` evaluates `n` once. A negative count is a runtime error and the body does not run. Zero runs the body no times.

`while cond { ... }` (v0.11) evaluates `cond`, a `bool` (`SFR-E0026` otherwise), before every iteration. `break` leaves the innermost `while`, `for`, or `repeat`; `continue` starts its next iteration. Either one outside a loop is `SFR-E0038`, and statements after them in the same block are unreachable (`SFR-E0017`). The move checker follows each path to where it ends (v0.69): a value moved on a path that ends in `return` or `panic` is still there on the other paths, and a move inside a loop followed by `return` is not `SFR-E0030`; see `memory-safety.md`. `while`, `break`, and `continue` are reserved words since v0.11.

`for i in a..b { ... }` (v0.28) counts `i` through the `int`s from `a` up to but not including `b`; `a..=b` includes `b`. Both bounds are `int`s (`SFR-E0008`), evaluated once before the first iteration, and a range whose end is not after its start (`5..2`, `3..=2`) runs no times. Counting never overflows, even up to the largest `int`. `i` is an immutable `int`. Until v0.58 a range was only the source of a `for` loop or, since v0.42, a `match` pattern, and written anywhere else it was a syntax error (`SFR-E0005`). Since v0.58 it is a value of type `range` wherever an expression goes, and `for` goes through a range value, with its step, the same way; see "Ranges as values and steps (v0.58)".

`for i, x in xs { ... }` (v0.28) also binds the position of each element, from 0, to the first name, as an immutable `int`. It works with `xs`, `&xs`, and `&mut xs`, with the same move and borrow rules as `for x in ...`. A range has no separate index (`SFR-E0005` for `for i, x in 0..3`, and since v0.58 `SFR-E0011` for a range value, `for i, x in r`).

`for key in &m` (v0.33) loops over a map's keys, in key order, and `for key, value in &m` over its entries, with `value` a read-only borrow of each value. `for key, value in m` moves the map in and owns each entry. While a loop borrows a map, the map cannot be changed (`SFR-E0035`).

`for key, value in &mut m` (v0.51) changes a map's values in place, in key order:

```sfr
mut prices := {"cake": 4.25d, "tea": 2.80d}
for name, price in &mut prices {
    price = round_to(price * 110d / 100d, 2)
}
echo(prices)                         (* {"cake": 4.68, "tea": 3.08} *)
```

`value` is a `&mut` loan of the entry's value, used exactly as `v` in `for v in &mut xs`: assign it (`value = ...`), assign its fields and elements (`value.count = ...`, `value[0] = ...`), lend it on (`push(&mut value, 1)`, `inc(&mut value)`), call its `&mut` methods (`value.insert(k, v)` when the values are maps), or loop over it again (`for x in &mut value`). `key` is a read-only copy of the key (`SFR-E0012` to assign it); keys cannot change in place, because the map is ordered by them. The map must be `mut` or a `&mut` parameter (`SFR-E0033`), and while the loop runs the body cannot mention it at all (`SFR-E0035`), so no entry is added or removed during the loop; `insert` and `remove` after it. Moving `value` out is `SFR-E0034`; `clone(value)` copies it.

Over `&mut m` a loop needs both names. With one name, `for key in &m` gives the keys (v0.33), and a loan of keys alone could change nothing, while making one name mean the values over `&mut m` would give one form two meanings. So `for key in &mut m` is `SFR-E0011`, with `for key, value in &mut m` as the fix (or `&m` to read the keys). A tuple pattern cannot take the values apart over `&mut m` either (`SFR-E0043`, as over `&mut xs`, v0.37): `for key, (a, b) in &mut m` would bind read-only copies of the parts, so nothing could be written back. Name the value and write `value.0 = ...`; to read the parts, loop over `&m`.

`for (a, b) in xs { ... }` (v0.37) takes each element apart with a tuple pattern; see "Tuple patterns".

`for x in array { ... }` binds `x` as immutable for each element; a loop variable cannot be declared `mut` (`SFR-E0012`'s fix says to loop over `&mut array`, or to copy `x` into a `mut` local, v0.54). The array is moved into the loop once, up front. Later uses of that binding are use-after-move (`SFR-E0028`). Write `for x in &array { ... }` to borrow the array instead: it stays usable after the loop, and `x` is a read-only borrow of each element. `x` cannot be assigned. Index assignment is `name[i] = expr`, or nested `name[i][j] = expr` (v0.8), on a `mut` array or a `&mut` borrow. Assigning into a temporary, such as `[[1]][0][0] = 2`, is a syntax error (`SFR-E0005`). Indexes start at 0. A negative index is out of bounds.

`clone(expr)` deep-copies `expr` and does not move it. Move and copy rules are in `docs/memory-safety.md`. Since v0.68 a `string` is copied like an `int`, with no change to the syntax: `t := s`, `f(s)`, `s := xs[i]`, and `d := inv.due_date` leave `s`, `xs`, and `inv` usable, and `clone(s)` is still accepted.

A `block` statement is a bare `{ ... }`. Its bindings, and any loans held by them, end at `}`.

## Built-in functions

**These names are reserved for functions (v0.74).** A program may not declare a function with the name of a built-in function or of a function of the prelude (`map`, `filter`, `fold`, `any`, `all`, `count`, `position`, `sort_by`, `hex`, `oct`, `bin`, since v0.86 `db_transaction`, and since v0.92 `db_retry`), in any file: the main program, an imported file, a library behind an alias, a package. It is `SFR-E0007`, and the fix names what the built-in does and a free name (`sum_of`). Until v0.73 such a function took the name, which let the code under a contract change what `sum`, `sign`, `len`, or `all` mean in the clause that checks it. A local, a parameter, a field, or a method may still have one of these names; none of them answers a call `sum(xs)` in a clause. A struct, an enum, a trait, or a constant with one of these names still takes the name, and a call of it is then an error (`SFR-E0010`, `SFR-E0041`), never another function. The same holds for the methods the prelude gives `Option` and `Result`: a program may add methods to them, and a method named like one they have is `SFR-E0007`, where until v0.73 it replaced the prelude's. Since v0.77 the three JSON built-ins, `from_json`, `to_json`, and `to_json_numbers`, are reserved for everything: no method, field that holds a function, local, parameter, constant, type, trait, type parameter, or variant may have one of those names (see "Typed JSON (v0.77)").

Since v0.72 a built-in may be written as a method of its first argument, `xs.push(v)` for `push(&mut xs, v)` and `s.trim()` for `trim(s)`, when the value's type declares no method of that name, and a built-in that only reads its arguments takes `&place` for any of them, `len(&xs)`. See "Less friction where it protects nothing (v0.72)".

| Call | Result | Notes |
| --- | --- | --- |
| `len(x)` | `int` | Elements of an array, or Unicode scalars of a string. Reads `x`. Since v0.58 the numbers of a range, `SFR-E0020` at run time when they are more than the largest `int`. |
| `contains(xs, v)` | `bool` | Whether some element equals `v`. For two strings (v0.15), whether `v` occurs in `xs`. Since v0.58, whether the `int` `v` is one of the numbers of a range. Reads both. |
| `step(r, n)` | `range` | `r` counted by `n` instead of its own step (v0.58). A negative `n` counts down. A literal `0` is `SFR-E0082`; a 0 found at run time is `SFR-E0047`. |
| `to_array(r)` | `[int]` | The numbers of the range `r`, in order (v0.58). More than 1,000,000 is `SFR-E0047` at run time. |
| `slice(x, start, end)` | same as `x` | Copy of elements (or scalars) `start..end` of an array or string. Reads `x`. Needs `0 <= start <= end <= len(x)`, else `SFR-E0021` at run time. |
| `push(&mut xs, v)` | `int` | Appends `v` (moving it in) and returns the new length. Where `xs` already is a `&mut` borrow, `push(xs, v)` is the same call (v0.81), and so for `pop`, `sort`, `reverse`, and `sort_by`; a function of the program takes `&mut xs` all the same. |
| `pop(&mut xs)` | element type | Removes and returns the last element. An empty array is `SFR-E0037` at run time. |
| `sort(&mut xs)` | `int` | Sorts an `[int]`, `[float]` (v0.26), `[decimal]` (v0.30), `[money]` (v0.46, one currency, else `SFR-E0070`), `[date]` (v0.73, calendar order), or `[string]` in place, ascending (strings by Unicode scalar), and returns the length (v0.15). |
| `reverse(&mut xs)` | `int` | Reverses an array in place and returns the length (v0.15). |
| `to_string(x)` | `string` | Any value, written as `echo` writes it (v0.15). |
| `split(s, sep)` | `[string]` | The pieces of `s` between occurrences of `sep`. Adjacent separators give `""`. An empty `sep` is `SFR-E0047` at run time; use `chars`. On `money`, see `split(m, n, leftover)`. |
| `join(parts, sep)` | `string` | The strings of `parts: [string]` with `sep` between them. |
| `trim(s)` | `string` | `s` without leading and trailing Unicode whitespace. |
| `trim_start(s)`, `trim_end(s)` | `string` | `s` without leading, or without trailing, Unicode whitespace (v0.61). |
| `chars(s)` | `[string]` | One one-scalar string per Unicode scalar of `s`. |
| `upper(s)`, `lower(s)` | `string` | Unicode case mapping. `upper("ß")` is `"SS"`. |
| `starts_with(s, p)`, `ends_with(s, p)` | `bool` | Whether `s` begins or ends with `p`. |
| `replace(s, from, to)` | `string` | Every occurrence of `from` replaced. An empty `from` is `SFR-E0047`. |
| `abs(n)`, `min(a, b)`, `max(a, b)` | `int` or `float` | Arguments of one type, `int` or (v0.26) `float`, or (v0.30) `decimal`, or (v0.46) `money` in one currency (`SFR-E0070` otherwise). `min` and `max` also of two `date`s, the earlier and the later (v0.73). `abs` of the smallest `int` is `SFR-E0020`. |
| `pow(base, exp)` | `int` or `float` | On `int`s, checked: overflow is `SFR-E0020`, a negative `exp` is `SFR-E0047`. On `float`s (v0.26), an infinite result is `SFR-E0020` and a negative base with a fractional exponent `SFR-E0047`. |
| `parse_int(s)` | `Result[int, string]` | The integer `s` spells like an `int` literal: an optional `-`, then digits, no spaces or `+`. Otherwise `Err` with a message (v0.17). |
| `parse_int_base(s, base)` | `Result[int, string]` | The integer `s` spells in `base` (2 to 36): an optional `-`, then digits and letters of that base in either case, no spaces, `+`, or prefix such as `0x`. Otherwise `Err` with a message, also when it does not fit in an `int`. A literal `base` outside 2 to 36 is `SFR-E0087`, a value found at run time `SFR-E0047` (v0.61). |
| `to_base(n, base)` | `string` | The `int` `n` in `base` (2 to 36), with lower-case letters and a `-` when negative: `to_base(255, 16)` is `"ff"`, `to_base(-5, 2)` is `"-101"`. No prefix. The base is checked as for `parse_int_base` (v0.61). |
| `group_digits(x, sep)` | `string` | An `int`, `decimal`, or `money` written as `echo` writes it, with `sep` between each three digits of the whole part, from the right: `group_digits(-1234567, ",")` is `"-1,234,567"`, `group_digits(1234.5d, ",")` is `"1,234.5"`, and `group_digits(money(1234.5d, "USD"), ",")` is `"USD 1,234.50"`. The fraction is kept as it is. A result over 1,000,000 characters is `SFR-E0047` (v0.61). |
| `find(s, part)` | `Option[int]` | Index, in Unicode scalars, of the first occurrence of `part` (v0.17). |
| `args()` | `[string]` | The program's arguments: everything after `--` on the `sarfar run` command line (v0.18). Under `--strict` (v0.79), needs `@allow(args)` in the calling file. |
| `read_line()` | `Option[string]` | The next line of standard input without its line ending, or `None` at the end (v0.18). Since v0.78 a line that is not UTF-8 stops the program (`SFR-E0047`) instead of ending the input. Under `--strict` (v0.79), needs `@allow(stdin)` in the calling file. |
| `read_input()` | `Result[string, string]` | All of standard input that is left, as one string; an `Err` that names the offset where it is not UTF-8, counted from where earlier `read_line` calls stopped (v0.78). No method form. `read_input` is a new built-in name: a program of v0.77 with its own function of that name gets `SFR-E0007`. Under `--strict` (v0.79), needs `@allow(stdin)` too, and under a memory limit it is counted like `read_file`: no more of the input than the limit is read. |
| `print(x)` | `int` | Writes `x` like `echo`, without the newline; returns the number of scalars written (v0.18). |
| `read_file(path)` | `Result[string, string]` | The file's text. Needs `--allow-read` (see `docs/security.md`); otherwise `Err("permission denied ...")` (v0.18), which names the `allow_read` argument instead under `sarfar mcp` (v0.47). Once a program declares capabilities, needs `@allow(read...)` in the calling file (v0.52). |
| `write_file(path, text)` | `Result[int, string]` | Creates or replaces the file and returns the bytes written. Needs `--allow-write` (v0.18). Once a program declares capabilities, needs `@allow(write...)` in the calling file (v0.52). |
| `env(name)` | `Option[string]` | The environment variable `name` of the process, or `None` when it is not set (v0.67). Needs `--allow-env` or `--allow-env=NAME,...` (`allow_env` under `sarfar mcp`); without it the call stops the program with `SFR-E0094`. A name that is empty or holds `=` is `SFR-E0047`. A value that is not UTF-8 has U+FFFD in place of the bytes that are not. Once a program declares capabilities, needs `@allow(env...)` in the calling file. |
| `env_secret(name)` | `Option[secret[string]]` | `env(name)` whose value is a `secret[string]` from the start (v0.76): the same grant, declaration, and errors. See "Secret values (v0.76)". |
| `db_query(db, sql, values...)` | `Result[[T], string]` | Every row of a query of the database `db`, each as a `T` (v0.86). `T` comes from the place the result goes, as for `from_json`. `db` and `sql` are plain string literals (`SFR-E0124`), and one value follows for each of `$1`, `$2`, ... in `sql`. Needs `@allow(db_read: "db")` or `@allow(db_write: "db")` in the calling file, and `--allow-db-read` or `--allow-db-write`. No method form. See `docs/databases.md`. |
| `db_query_one(db, sql, values...)` | `Result[T, string]` | The one row of a query; none or more is an `Err` (v0.86). |
| `db_query_optional(db, sql, values...)` | `Result[Option[T], string]` | The one row of a query, or `None`; more is an `Err` (v0.86). |
| `db_execute(db, sql, values...)` | `Result[int, string]` | The number of rows a statement changed that returns none (v0.86). Needs `@allow(db_write: "db")`. |
| `db_transaction(db, f)` | `Result[T, string]` | Runs `f`, a `fn() -> Result[T, string]`, in one transaction of the database `db`: kept when `f` returns `Ok`, taken back when it returns `Err` or the program stops (v0.86). A function of the prelude; `db` is a plain string literal all the same. |
| `db_retry(times, f)` | `Result[T, string]` | Calls `f`, a `fn() -> Result[T, string]`, again, up to `times` times in all, while the database refuses it because of another transaction (`SQLSTATE 40001` or `40P01`; v0.92). Any other `Err` is given back at once. A function of the prelude. |
| `require_approval(text, values...)` | nothing | Goes on only when a person approved exactly this text and these values, and ends the run otherwise (`SFR-E0128`, `SFR-E0129`; v0.87). `text` is a string literal, and each value in its `{...}` or after it is a name or a field of one (`SFR-E0130`), of a type JSON carries. Not in a contract. No method form. See `docs/approvals.md`. |
| `expect_approved(text)`, `expect_denied(text)` | nothing | In a `test` block only (`SFR-E0130`): the answer to the next question of the code under test, which must be `text` (v0.87). The test ends, and passes, at a no it expected. |
| `secret(v)` | `secret[T]` | `v` wrapped as a secret (v0.76). Takes `v` as a call does. |
| `reveal(s)` | `T` | The value inside a `secret[T]` (v0.76). The calling file declares `@allow(reveal)` (`SFR-E0118`). |
| `mask(s, keep)` | `string` | `****` and the last `keep` characters of a `secret[string]` or `secret[int]` (v0.76); `keep` from 0 to half the value's characters (`SFR-E0119`). |
| `redact(v)` | `string` | `v` as `echo` prints it, with each secret in it written `<secret>` (v0.76). |
| `to_float(n)` | `float` | An `int`, or (v0.30) a `decimal`, as the nearest float (v0.26). |
| `to_int(x)` | `int` | A `float` or (v0.30) `decimal` without its fraction, toward zero. Outside `int` is `SFR-E0020` (v0.26). |
| `to_int(d, r)` | `int` | The `decimal` `d` rounded to a whole number as `r: Rounding` says: `to_int(2.5d, Rounding.HalfUp)` is `3`, `to_int(-2.1d, Rounding.Floor)` is `-3`. Outside `int` is `SFR-E0020` (v0.71). |
| `floor(x)`, `ceil(x)`, `round(x)` | `float` | Round down, up, or to the nearest, halves away from zero: `round(2.5)` is `3.0` (v0.26). |
| `sqrt(x)` | `float` | Square root. A negative `x` is `SFR-E0047` (v0.26). |
| `parse_float(s)` | `Result[float, string]` | The float `s` spells like a literal, with an optional `-`: `"2.5"`, `"-3"`, `"1e3"`. No spaces, `+`, `inf`, or `nan` (v0.26). |
| `to_fixed(x, places)` | `string` | The `float` `x` rounded, halves away from zero, to `places` decimals (0 to 17) and written with exactly that many: `to_fixed(2.5, 0)` is `"3"` (v0.26). Since v0.61 also a `decimal`, with 0 to 18 places, rounded half away from zero as `round_to` rounds and never overflowing: `to_fixed(2.345d, 2)` is `"2.35"`, `to_fixed(1.5d, 3)` is `"1.500"`. A value that rounds to zero is written without a `-` (`"0.00"`). A literal number of places out of range is `SFR-E0087`; one found at run time is `SFR-E0047`. |
| `to_fixed(d, places, r)` | `string` | The `decimal` `d` rounded to `places` places as `r: Rounding` says, and written with exactly that many: `to_fixed(2.345d, 2, Rounding.HalfEven)` is `"2.34"` (v0.71). |
| `lines(s)` | `[string]` | `s` split at each `\n`, without a `\r` before it and without an empty line after a final `\n`. `lines("")` is `[]` (v0.34). |
| `words(s)` | `[string]` | `s` split at runs of Unicode whitespace, with no empty strings (v0.34). |
| `pad_start(s, width, fill)`, `pad_end(s, width, fill)` | `string` | `s` with the one-character `fill` added in front of or after it until it is `width` characters long. A longer `s` is returned whole; a negative `width` adds nothing. A `fill` that is not exactly one character, or a `width` above 1,000,000, is `SFR-E0047` (v0.34). |
| `pad_center(s, width, fill)` | `string` | Like `pad_start`, with the fill on both sides; when it does not split evenly, the extra one goes after: `pad_center("ab", 5, "*")` is `"*ab**"` (v0.61). |
| `repeated(s, n)` | `string` | `n` copies of `s`, one after the other. A negative `n`, or a result over 1,000,000 characters, is `SFR-E0047` (v0.34). |
| `last_find(s, part)` | `Option[int]` | Index, in Unicode scalars, of the last occurrence of `part` (v0.34). |
| `strip_prefix(s, p)`, `strip_suffix(s, p)` | `Option[string]` | `s` without `p` at its start or end, or `None` when it does not start or end with `p` (v0.34). |
| `char_code(c)` | `int` | The Unicode code of the one character `c`; another length is `SFR-E0047` (v0.34). |
| `from_char_code(n)` | `string` | The one-character string with code `n`. A negative `n`, a surrogate (55296 to 57343), or a code above 1114111 is `SFR-E0047` (v0.34). |
| `is_digit(s)`, `is_alpha(s)`, `is_space(s)` | `bool` | `s` is not empty and every character is an ASCII digit, an ASCII letter, or whitespace (v0.34). |
| `to_decimal(n)` | `decimal` | The `int` `n` as a decimal (v0.30). |
| `round_to(d, places)` | `decimal` | `d` with exactly `places` places (0 to 18, else `SFR-E0047`), rounded half away from zero or padded: `round_to(2.345d, 2)` is `2.35` (v0.30). |
| `round_to(d, places, r)` | `decimal` | The same, rounded as `r: Rounding` says: `round_to(2.345d, 2, Rounding.HalfEven)` is `2.34` (v0.70). |
| `round_to(m, places, r)` | `money` | `m: money` rounded to `places` places, from 0 to its currency's (else `SFR-E0047`), as `r` says: `round_to(money(12.50d, "EUR"), 0, Rounding.HalfUp)` is `EUR 13.00`. Without `r` it is `SFR-E0098` (v0.70). |
| `parse_decimal(s)` | `Result[decimal, string]` | The decimal `s` spells: an optional `-`, digits, and an optional `.digits`. No exponent, no `d` (v0.30). |
| `money(amount, code)` | `money` | `amount: decimal` in the currency `code: string`. An unknown code or an amount finer than the currency's minor unit is `SFR-E0071`; see "Money" (v0.46). |
| `money(amount, code, r)` | `money` | `amount` rounded to the minor unit of `code` as `r: Rounding` says: `money(2.345d, "EUR", Rounding.HalfUp)` is `EUR 2.35`. An unknown code is `SFR-E0071` (v0.70). |
| `parse_money(s)` | `Result[money, string]` | The money `s` spells as `echo` writes it: a code, one space, and an amount, `"USD 19.99"` (v0.46). |
| `amount(m)`, `currency(m)` | `decimal`, `string` | The amount, with the currency's places, and the currency code (v0.46). |
| `split(m, n, leftover)` | `[money]` | `n` parts (1 to 1,000,000, else `SFR-E0047`) that add up to `m`: each is `m / n` rounded toward zero, and the minor units left over go where `leftover` says, `Leftover.Spread` (one each to the first parts), `Leftover.First`, or `Leftover.Last` (v0.46; the `Leftover` since v0.70, `SFR-E0098` without it). |
| `allocate(m, weights)` | `[money]` | Parts in proportion to `weights` that add up to `m`, by largest remainder. The weights are an `[int]` (v0.46), a `[decimal]`, or a `[money]` in one currency (v0.70; `SFR-E0070` for two). No weights, a negative one, or only zeros is `SFR-E0047`. |
| `convert(m, to, rate, r)` | `money` | `m` in the currency `to` at `rate: decimal` (above zero, else `SFR-E0047`), rounded as `r: Rounding` says. An unknown `to` is `SFR-E0071` (v0.46; the `Rounding` since v0.70, `SFR-E0098` without it). |
| `convert_div(m, to, rate, r)` | `money` | `m` divided by `rate: decimal`, in the currency `to`: the rate is how many units of `m`'s currency one unit of `to` costs, the other way round from `convert`'s. Exact, rounded once as `r` says; the rate, the code, and a missing `r` as for `convert` (v0.70). |
| `mul(m, by, r)` | `money` | `m: money` times `by`, a `decimal` or an `int`: the exact product, rounded once to the minor unit as `r: Rounding` says (v0.70). |
| `mul(a, b, places, r)` | `decimal` | The exact product of two decimals, rounded once to `places` places (0 to 18) as `r: Rounding` says (v0.71). `a * b` is exact, and stops with `SFR-E0100` when the product needs more than 18 places. |
| `div(m, by, r)` | `money` | `m: money` divided by `by`, a `decimal` or an `int`: the exact quotient, rounded once as `r` says. A `by` of zero is `SFR-E0019` (v0.70). |
| `div(a, b, places, r)` | `decimal` | Two `decimal`s: the exact quotient, rounded once to `places` (0 to 18, else `SFR-E0047`) places as `r` says, with exactly that many: `div(1d, 8d, 2, Rounding.HalfEven)` is `0.12`. A `b` of zero is `SFR-E0019`; leaving out the places or the rounding is `SFR-E0098` (v0.71). |
| `prorate(m, part, whole, r)` | `money` | `m * part / whole`, exact and rounded once as `r` says, for two `int`s, two `decimal`s, or two `money` values in one currency (`SFR-E0070` for two). A `whole` of zero is `SFR-E0019` (v0.70). |
| `ratio(a, b, places, r)` | `decimal` | `a / b` for two `money` values in one currency (`SFR-E0070` for two), the exact quotient rounded once to `places` (0 to 18) places as `r` says. A `b` of zero is `SFR-E0019` (v0.70; the places and the rounding since v0.71, `SFR-E0098` without them). |
| `sign(x)` | `int` | `-1`, `0`, or `1` for an `int`, a `decimal`, or `money` (v0.70). |
| `date(year, month, day)` | `date` | The day of three `int`s; one the calendar does not have, or a year outside 1 to 9999, is `SFR-E0103` (before the run when all three are literals). See "Dates" (v0.73). |
| `parse_date(s)` | `Result[date, string]` | The date `s` spells as exactly `YYYY-MM-DD`; anything else, or a day the calendar does not have, is `Err` with the reason (v0.73). |
| `T.from_json(text)`, `from_json(text)` | `Result[T, string]` | `text` read as one JSON document of the type `T`, strictly and exactly (v0.77): `T` is the struct or enum the call names, or the declared type of the place the result goes; with neither it is `SFR-E0048`. Wrong data is `Err` with its path. A type JSON cannot carry is `SFR-E0114`. See "Typed JSON (v0.77)" and `json.md`. |
| `to_json(v)`, `to_json_numbers(v)` | `string` | `v` as one line of JSON, which `from_json` reads back as an equal value (v0.77). `to_json` writes `decimal` values and the amounts of `money` as strings, `to_json_numbers` as numbers. Reads `v`. A value nested more than 1000 levels deep is `SFR-E0047`. |
| `year(d)`, `month(d)`, `day(d)` | `int` | The parts of a `date` (v0.73). |
| `weekday(d)` | `int` | 1 for Monday to 7 for Sunday, as ISO 8601 numbers them (v0.73). |
| `day_of_year(d)`, `days_in_month(d)` | `int` | 1 for 1 January to 365 or 366; the days of `d`'s month, 28 to 31 (v0.73). |
| `is_leap_year(y)` | `bool` | Whether the `int` year `y`, 1 to 9999 (else `SFR-E0103`), has a 29 February (v0.73). |
| `start_of_month(d)`, `end_of_month(d)` | `date` | The first and the last day of `d`'s month (v0.73). |
| `days_between(a, b)` | `int` | The calendar days from `a` to `b`, negative when `b` is earlier (v0.73). |
| `add_days(d, n)` | `date` | `n` days later, or earlier for a negative `n`; outside the range is `SFR-E0103` (v0.73). |
| `add_months(d, n, rule)`, `add_years(d, n, rule)` | `date` | `n` months or years later on the same day of the month; `rule: MonthEnd` says what a day the month lacks does, `MonthEnd.Clamp` (the last day) or `MonthEnd.Reject` (`SFR-E0103`). Without `rule` it is `SFR-E0098` (v0.73). |
| `months_between(a, b, rule)` | `int` | The whole months from `a` to `b` under `rule: MonthEnd`; see "Dates" (v0.73). |
| `day_count(a, b, convention)` | `int` | The days from `a` to `b`, not before `a` (`SFR-E0103`), under `convention: DayCount`: `Actual`, `Thirty360European` (30E/360), `Thirty360BondBasis` (30/360 Bond Basis), or `Thirty360US` (30/360 US, SIA). Without it, `SFR-E0098` (v0.73). |
| `sum(xs)` | element type | The elements of an `[int]`, a `[decimal]`, or a `[money]` added up (v0.74), checked like `+`: an overflow is `SFR-E0020`, and money in two currencies `SFR-E0070`. Reads `xs`, as written or as `&xs`. No `int`s or `decimal`s add up to `0`. No money has no currency, so `sum` of an empty `[money]` stops the program with `SFR-E0047`, whose fix names the next form. |
| `sum(xs, zero)` | element type | The same sum, starting from `zero`, a value of the element type (v0.74): `sum(parts, money(0d, "EUR"))` is `EUR 0.00` for no parts, and `sum(costs, vat)` adds `vat` to the costs. |
| `panic(message)` | any | Stops the program with `SFR-E0061`; see "Option and Result combinators, and `panic`" (v0.35). |
| `assert(cond)` | `bool` | `true` when `cond: bool` holds; otherwise stops with `SFR-E0059`, quoting `cond` (v0.24). |
| `assert_eq(left, right)` | `bool` | `true` when the two values, of one type, are equal as by `==`; otherwise stops with `SFR-E0059`, showing both. Reads both arguments (v0.24). |

`string + string` joins two strings (v0.15). The left operand decides: `+` adds two `int`s or joins two `string`s, and mixing them is `SFR-E0008`. Use `to_string(n)` to put a number in a string, or interpolation: `"total {n}"`.

`push`, `pop`, `sort`, and `reverse` change the array, so they take `&mut xs`, written at the call like any mutable loan, and the borrow rules apply: `push(&mut xs, xs[0])` and `push` inside `for x in &xs` are `SFR-E0035`. Passing `xs` instead of `&mut xs` is `SFR-E0008`, with `&mut xs` as the suggested fix. Wrong argument types are `SFR-E0008`; a wrong argument count is `SFR-E0009`.

## Formatting numbers and text (v0.61)

```sfr
main {
    total := money(31890.32d, "USD")
    echo("{pad_end("total", 10, ".")}{pad_start(group_digits(total, ","), 16, " ")}")
    echo("rate {to_fixed(0.0825d * 100d, 2)}%, id {hex(48879)}")
}
```

prints `total.....   USD 31,890.32` and `rate 8.25%, id beef`.

Interpolation is a core form, `"{expr}"`, and stays one: there is no format spec inside the braces, such as `"{x:.2}"` or `"{n:>8}"`. A template calls functions inside the braces instead, the same functions any other code calls, so there is one way to format a value and nothing new to parse, highlight, or check: `to_fixed` for places, `group_digits` for thousands separators, `pad_start`, `pad_end`, and `pad_center` for columns, and `to_base`, `hex`, `oct`, and `bin` for other bases. Widths count Unicode scalars, as `len` does, so a column of `"日本"` is two wide.

Rounding follows the type. `to_fixed` of a `float` or a `decimal` rounds half away from zero, as `round` and `round_to(d, places)` do, and `to_fixed(d, places, r)` (v0.71) as `r` says; `money` is only rounded where a call names the `Rounding` (v0.70: `mul`, `div`, `prorate`, `convert`, `convert_div`, `round_to(m, places, r)`, `money(d, code, r)`), and `group_digits` writes it with exactly the currency's places, never rounding it again. Round a `decimal` first with `round_to` when `group_digits` should show fewer places.

The prelude adds `hex(n)`, `oct(n)`, and `bin(n)`, written in SARFAR as `to_base(n, 16)`, `to_base(n, 8)`, and `to_base(n, 2)`: lower-case digits, a `-` for a negative `n`, and no prefix, so `"0x" + hex(n)` adds one, and `parse_int_base` reads them back. Like the names of the other prelude functions, `hex`, `oct`, and `bin` are reserved since v0.74: a program's own function of that name is `SFR-E0007`.

A literal number of places or base that the function cannot use, `to_fixed(x, 20)` or `to_base(n, 1)`, is `SFR-E0087` before the program runs; the same value known only at run time is `SFR-E0047`.

## Option and Result combinators, and `panic` (v0.35)

```sfr
main {
    port := find("host:8080", ":").map(fn(i: int) -> int { i + 1 }).unwrap_or(0)
    n := parse_int("42").map_err(fn(e: string) -> string { "bad port: " + e }).expect("a valid port")
    echo(n)
}
```

The prelude adds methods to `Option[T]`:

| Method | Result |
| --- | --- |
| `o.map(f: fn(T) -> U)` | `Option[U]`: `f` of the value, or `None` |
| `o.and_then(f: fn(T) -> Option[U])` | `Option[U]`: `f` of the value, or `None` |
| `o.filter(keep: fn(T) -> bool)` | `Option[T]`: the value if `keep` accepts it, else `None` |
| `o.ok_or(error: E)` | `Result[T, E]`: `Ok` of the value, or `Err(error)` |
| `o.unwrap_or_else(f: fn() -> T)` | `T`: the value, or `f()` |
| `o.expect(message: string)` | `T`: the value, or stop with `SFR-E0061` and the message |

and to `Result[T, E]`:

| Method | Result |
| --- | --- |
| `r.map(f: fn(T) -> U)` | `Result[U, E]`: the value changed by `f`, or the same error |
| `r.map_err(f: fn(E) -> F)` | `Result[T, F]`: the same value, or the error changed by `f` |
| `r.and_then(f: fn(T) -> Result[U, E])` | `Result[U, E]`: `f` of the value, or the same error |
| `r.unwrap_or_else(f: fn(E) -> T)` | `T`: the value, or `f` of the error |
| `r.expect(message: string)` | `T`: the value, or stop with `SFR-E0061`, the message, and the error |

`map`, `and_then`, `filter`, `ok_or`, and `map_err` borrow the option or result (`self: &...`) and work on a copy of its value, so it stays usable. `unwrap_or_else` and `expect` take it, like `unwrap_or`. On a field, an element, or a borrow, which nothing can be moved out of, `unwrap_or`, `unwrap_or_else`, `expect`, and `Result`'s `ok` read a copy instead when everything inside is of a copied type (v0.81): `l.paid.unwrap_or(zero)` with `l: &Line` and `paid: Option[money[EUR]]`. A payload that moves (`Option[[int]]`), one of a type parameter's type, and a function value still need `clone(l.parts).unwrap_or([])` (`SFR-E0029`, `SFR-E0034`), and an owned local still moves into the call. A program that declares its own method with one of these names on `Option` or `Result` uses its own.

`panic(message: string)` stops the program with `SFR-E0061` and `stopped: ` followed by the message. It never returns, so it has the type its place expects: `else { panic("...") }` can end a branch of any type, and with nothing expected (`x := panic("...")`) it is an `int`. A statement `panic(...)` ends its block like `return`: a function may end in one instead of a `return`, and a statement after one is `SFR-E0017`. Since v0.74 a program cannot declare a function named `panic` (`SFR-E0007`), so a call `panic(...)` always stops the program; a type the program declares with that name still takes it, and a call is then an error.

## Constants (v0.36)

```sfr
const APP := "shop"
const VERSION := 3
const BANNER := "{APP} v{VERSION}"
const TAX_RATE: decimal := 0.08d
const SIZES := ["S", "M", "L"]

main {
    echo(BANNER)
    for size in SIZES {
        echo(size)
    }
}
```

`const NAME := value` or `const NAME: type := value` declares a constant at the top level, in any file of the program; `const` inside a block is `SFR-E0005`, and a local is written `NAME := value` there. Its value must be a constant expression: literals, other constants, unary and binary operators, string interpolation, and arrays, tuples, maps, sets (v0.38), struct literals, and enum variants built from them, as well as an element or field of those (`PRIMES[0]`, `ORIGIN.x`). A call, a function, a closure, `if`, `match`, `?`, or a name that is not a constant is `SFR-E0062`, reported at the first such part, and so are constants that depend on each other in a cycle. A positional struct literal, `Point(0, 0)`, is the usual `SFR-E0041`. Constants may use constants declared later; the order they are written in does not matter. With a type written, the value must have it (`SFR-E0008`).

Every constant is computed once, before `main` or a test starts, so an error in one, such as an overflow, is reported then, with its usual id. Each use of a constant is a fresh copy of its value: using a `string` or array constant never moves anything, and `mut copy := LIST` gives a local that can change. A constant itself cannot change: assigning it is `SFR-E0012`, and lending it as `&mut` is `SFR-E0033`; `&LIST` lends it for reading.

Constants share the namespace of functions, structs, enums, and traits (`SFR-E0007`). A local may shadow one for the rest of its block. A constant is not a function (`SFR-E0010` when called). A constant named like a built-in function or a prelude function takes the name in the program, so `max(1, 2)` beside `const max := 10` is `SFR-E0010`, an error and never another function; the prelude keeps using the built-ins. (A function of such a name is `SFR-E0007` since v0.74.) `const` is a reserved word since v0.36.

## Sets (v0.38)

```sfr
mut seen: Set[string] := {}
seen.insert("a")
tags := {"red", "blue", "red"}
echo(tags)                              (* {"blue", "red"} *)
more := {"green", "red"}
echo(tags.union(&more))                 (* {"blue", "green", "red"} *)
```

`Set[T]` holds values of type `int`, `string`, or `date` (v0.73) (`SFR-E0008` for others), each at most once, kept in order: numbers ascending, strings by Unicode scalar, dates in calendar order, so `echo` and loops give the same result every run. A literal is `{a, b, ...}`, with at least one value; a `{` whose first value is followed by `,` or `}` is a set, and one followed by `:` is a map (mixing the two is `SFR-E0005`). `{}` is an empty map, except where a `Set` is expected, as in `s: Set[int] := {}` or `s == {}`, where it is an empty set; with no expected type it is `SFR-E0048`.

| Method | Result | Notes |
| --- | --- | --- |
| `s.insert(x)` | `bool` | Adds `x`; `true` when it was not there. Needs `mut s` (`self: &mut`). |
| `s.remove(x)` | `bool` | Removes `x`; `true` when it was there. Needs `mut s`. |
| `s.has(x)` | `bool` | |
| `s.len()` | `int` | |
| `s.values()` | `[T]` | In order. |
| `s.union(&t)`, `s.intersection(&t)`, `s.difference(&t)` | `Set[T]` | A new set; `t` is borrowed and both sets are unchanged. Passing `t` without `&` is `SFR-E0008`. |

`for x in &s` and `for x in s` loop over the values in order, and `for i, x in &s` adds each value's position, as for an array. A set cannot be looped over as `&mut s` (`SFR-E0011`), because a value changed in place could break the set's order and uniqueness; build a new set from `&s` instead. A set cannot change while a loop borrows it (`SFR-E0035`). A set moves like a map, `==` compares sets, `clone` copies one, and `echo` prints `{1, 2}` (strings quoted). A set literal built from constant values is a constant expression, so `const PRIMES := {2, 3, 5}` and `const NONE: Set[int] := {}` are constants (v0.36), and a constant set cannot be changed with `insert` or `remove` (`SFR-E0033`). `Set` is a built-in name (`SFR-E0007`), including for a constant, and `Set[T]` takes one type argument (`SFR-E0048`).

## Default field values and `..base` (v0.41)

```sfr
struct Settings {
    name: string,
    port: int := 8080,
    debug: bool := false,
    tags: [string] := []
}

main {
    base := Settings(name: "api")              (* port 8080, debug false, tags [] *)
    dev := Settings(debug: true, ..clone(base)) (* the rest from base *)
}
```

A struct field may declare a **default**, `field: type := value`. A literal may leave out every field that has one, and gets the default; a field without a default must still be written (`SFR-E0041`). A struct whose every field has a default can be built as `Name()`. Each literal gets a fresh copy of the default, so changing one value's `tags` never changes another's.

A default is a constant expression, by the same rule as a constant's value (v0.36): literals, constants, unary and binary operators, string interpolation, and arrays, tuples, maps, sets (v0.38), struct literals (`..base` included), and enum variants built from them, as well as an element or field of those, so `port: int := DEFAULT_PORT` and `label: string := "{APP}-api"` are defaults. A call, `panic(...)` included, a function, a closure, `if`, `match`, `?`, or a name that is not a constant is `SFR-E0041` here, reported at the first such part, and so is a struct literal inside a default that leaves out fields, so defaults never expand without end. A use of a constant in a default reads the constant, even where a local of the same name is in scope. A default is type-checked once, against the field's type (`SFR-E0008`). A field whose type mentions a type parameter of the struct cannot have a default (`SFR-E0041`). The fields of an enum variant have no defaults (`SFR-E0005`).

A struct literal may end with `..base`: every field not written comes from `base`, a value of the same struct (`SFR-E0008` otherwise, including type arguments that disagree with the written fields). The written fields' values run first, in the order written, then `base`, once. `base` is moved, whole, even if every field is written, so write `..clone(base)` to keep using it, and a borrow cannot be the base (`SFR-E0034`). With `..base`, defaults are not used. Once the written fields fix the struct's type arguments, `base` is expected to have that type, so `..panic("...")` (v0.35) is a base that stops the program. An enum variant takes no `..base` (`SFR-E0041`). `..base` comes last (`SFR-E0005`).

A constant's value (v0.36) may use a struct literal that leaves out fields with defaults, which are written into it, or that ends with `..base` whose base is a constant expression (`SFR-E0062` otherwise). A constant that reaches itself through such a base or through a default it leaves out, as in `const X := C()` with `n: int := X.n` in `C`, is a cycle (`SFR-E0062`).

## Ranges as values and steps (v0.58)

```sfr
main {
    week := 1..=7
    echo(week)                         (* 1..=7 *)
    echo(len(week))                    (* 7 *)
    evens := step(0..10, 2)
    echo(evens)                        (* step(0..10, 2) *)
    echo("{evens.start} to {evens.end} by {evens.step}")   (* 0 to 10 by 2 *)
    for n in step(10..=0, -5) {        (* 10, 5, 0 *)
        echo(n)
    }
    xs := to_array(evens)
    echo(map(&xs, fn(n) { n * n }))    (* [0, 4, 16, 36, 64] *)
    echo(contains(evens, 4))           (* true *)
}
```

`a..b` and `a..=b`, with `int` bounds (`SFR-E0008` otherwise), is a value of the built-in type `range`, written anywhere an expression goes: bound with `:=`, passed and returned, kept in an array, a tuple, a struct field, or a map's value, captured by a closure, and given to `echo`. `range` is a type name like `money`, not a reserved word: a local or a function may still be named `range`, while a struct, enum, trait, or constant of that name is `SFR-E0007` and `range[int]` is `SFR-E0048`. A range is copied, like an `int`, so using it never moves it.

**Precedence.** `..` and `..=` bind looser than `+` and `-` and tighter than comparisons, so `0..n + 1` is `0..(n + 1)` and `r == 0..3` compares `r` with `0..3`. A range has one `..`: `0..3..5` is `SFR-E0005`. A field of a range literal needs parentheses, `(0..3).end`. Before v0.58 a range could only be a `for` source or a pattern, so every program that checked before keeps its meaning. The formatter writes ranges without spaces around `..`, and parentheses only where they are needed.

**Printing and equality.** `echo`, interpolation, and `to_string` write a range as it is written, `0..10` or `0..=10`, and one with a step other than 1 as the call that makes it, `step(10..=0, -2)`. Two ranges are equal when they are written alike: the same start, end, `..` or `..=`, and step. So `0..=9 != 0..10`, though their numbers are the same, and `step(0..10, 1) == 0..10`. Ordered comparisons, `min`, `max`, and `sort` do not take ranges (`SFR-E0008`).

**Fields.** `r.start`, `r.end`, and `r.step` are `int`s. They are read only: a range does not change in place, so `r.start = 1` is `SFR-E0012` even for a `mut r` (assign a new range, `r = 1..r.end`), and `&r.start` is `SFR-E0032`. Another field is `SFR-E0040`, and so is a method call, `r.len()`, whose fix names the built-ins below.

**Built-ins.** `len(r)` is how many numbers the range has, `contains(r, n)` whether the `int` `n` is one of them, `step(r, n)` the range counted by `n`, and `to_array(r)` its numbers as an `[int]`, which `map`, `filter`, and `fold` take: `xs := to_array(r)`, then `map(&xs, f)`. They are free functions, as `len` and `contains` are for arrays and strings; a built-in type has no methods of its own. A function you declare named `step` or `to_array` takes their place, as for any built-in. (The prelude's `fold` named its function parameter `step` until v0.58; it is now `combine`.) `len` of a range with more numbers than the largest `int`, such as every `int`, is `SFR-E0020`, and `to_array` of more than 1,000,000 numbers is `SFR-E0047`, whose fix is to loop over the range, which needs no array.

**Steps.** A range counts from `start` toward `end` by its step, 1 unless `step` set another. `step(r, n)` replaces the step of `r`, so `step(step(0..10, 2), 3)` is `step(0..10, 3)`. A positive step counts up and a negative one down: `step(10..=0, -2)` is 10, 8, 6, 4, 2, 0. `..` leaves the end out and `..=` counts it, in either direction, but only when the count reaches it: `step(0..=10, 3)` is 0, 3, 6, 9, and `step(10..0, -2)` stops at 2. A step that points away from the end gives no numbers, as `5..2` does: `step(0..10, -1)` is empty. A step of a literal `0` (or `-0`) would never reach the end and is `SFR-E0082` before the program runs; a step of 0 found when it runs, `step(r, n)` with `n` 0, stops it with `SFR-E0047`.

A step is a function rather than loop syntax such as `for i in 0..10 step 2`. The function works wherever a range does (a stepped range can be bound, passed, stored, and printed, not only looped over), needs no new reserved word or statement form, and leaves `for` with one rule: it goes through the numbers of its range, whatever made it.

**Loops.** `for i in r` binds `i` to each number of `r` in turn, as `for i in a..b` does (v0.28), by the step. Counting, `len`, `contains`, and `step` never overflow, even at the ends of `int` (`step(-9223372036854775808..=9223372036854775807, 9223372036854775807)` has 3 numbers). A range value has no index, so `for i, x in r` is `SFR-E0011`, and its numbers cannot change, so `for i in &mut r` is `SFR-E0011` too; `for i in &r` is the same as `for i in r`. Every turn counts toward the step limit (v0.40) of `sarfar test` and `sarfar mcp`, and the array `to_array` builds counts its size, as other built-ins' results do.

**Open ranges.** A range without a start or an end, `..5`, `..=5`, or `10..`, is a range pattern of `match` (v0.42), and nothing else. Where a value goes, such as after `:=`, as a `for` source, or as a call argument, it is `SFR-E0082`, and the fix writes both ends (`0..5`, `10..n`) or a `match` arm. `..base` at the end of a struct literal (v0.41) is not a range and is unchanged.

**Constants.** A range of constant expressions is one: `const WEEK := 1..=7`. A `step(...)` is a call, so `const EVENS := step(0..10, 2)` is `SFR-E0062`.

There are no ranges of anything but `int`s (`0.0..1.0` and `"a".."z"` are `SFR-E0008`), no ranges as map keys or set values, no `match` on a range (`SFR-E0043`; match on `r.start` or test `contains(r, n)`), and no trait implementations for `range` (`SFR-E0039`): keep the range in a struct, which can implement the trait.

## Less friction where it protects nothing (v0.72)

Eight shapes that AI models kept writing in the accounting benchmark, each refused by a rule that prevented no mistake. Six are now accepted, with the checks the longer form gets; two get a fix that names what to write. Nothing that was accepted before means something else now.

```sfr
struct Payment {
    payee: string,
    cents: int
}

is_exempt(p: &Payment, certs: &[string]) -> bool {
    return certs.contains(p.payee)             // contains(certs, p.payee)
}

post(totals: &mut Map[string, int], p: &Payment) {    // no `->`: returns nothing
    if p.cents == 0 {
        return
    }
    totals.insert(p.payee, totals.get(p.payee).unwrap_or(0) + p.cents)
}

taxed(payments: &[Payment], certs: &[string]) -> int {
    mut sum := 0
    for p in payments {                        // loops over the borrow
        if !is_exempt(p, certs) {              // `p` and `certs` are lent
            sum = sum + p.cents
        }
    }
    return sum
}
```

**1. A `for` loop over a borrow borrows.** `for x in xs` (and `for i, x in xs`, and the pattern forms) where `xs` is a borrow, or a place inside one, loops over the borrow exactly as `for x in &xs` does: a `&T` or `&mut T` parameter, a borrow local, the variable of a borrowing loop, or fields and indexes of one (`for line in inv.lines` with `inv: &Invoice`). The same holds for a map or a set behind a borrow. `x` is then a borrow of each element, `xs` is frozen while the loop runs (`SFR-E0035`), and moving `x` out is `SFR-E0034`. Over a `&mut` borrow the loop still only reads; write `for x in &mut xs` to change the elements. `for x in xs` on an owned array still moves it, and `for t in plan.tiers` on an owned `plan` is still `SFR-E0029`, whose fix is now `for t in &plan.tiers`.

**2. A place is lent where a parameter wants `&T`.** An argument of type `T` that is a place (a local, a parameter, or a constant, with any fields and indexes: `p`, `inv.lines`, `rows[0]`) is lent as a shared borrow when the parameter is `&T`, as if `&` were written: `is_exempt(p, certs)`. It works for functions, methods, generic functions (`first(xs)` for `first[T](xs: &[T])`, `map(xs, f)`), function values, and a `&dyn Trait` parameter, and the loan gets every check a written `&p` gets: it cannot sit next to a move or a `&mut` loan of the same value in the call, it cannot be returned out of the function that owns the value (`SFR-E0036`), and a borrow local made from it freezes the owner. `&mut` is never implicit: a `&mut T` parameter needs `&mut x` written (`SFR-E0008`, with that as the fix), because a change to the caller's value should be visible where it is asked for. A value without a name is not lent (`SFR-E0008`: bind it first).

**3. Built-ins as methods.** `recv.name(args)`, where the type of `recv` declares no method `name` and `name` is a built-in function whose first parameter accepts `recv`, means `name(recv, args)`: `xs.len()`, `xs.contains(v)`, `xs.slice(0, 2)`, `parts.join(",")`, `s.trim()`, `s.split(",")`, `s.starts_with(p)`, `n.abs()`, `m.amount()`, `price.mul(rate, Rounding.HalfUp)`, `a.div(b, 2, Rounding.HalfUp)` of two decimals (the longer forms of v0.71 are methods too, with the same counts and the same `SFR-E0098` when the rounding is left out), `r.len()`, `x.to_string()`. When the built-in changes its first argument (`push`, `pop`, `sort`, `reverse`), the receiver is lent as `&mut` for the call, as to a `self: &mut T` method, so it must be a `mut` place (`SFR-E0033`; `SFR-E0032` for a value without a name): `xs.push(v)` is `push(&mut xs, v)`. A declared method always wins: a method of the type's `impl`, a trait method of a built-in type, and the map and set methods (`m.len()`). The arguments are checked as the plain call's are, so `price.mul(rate)` is still `SFR-E0098`. A local with the name of a built-in does not hide the method form. A value of a type parameter or a `dyn` type has only the methods of its bounds or traits: write `to_string(x)` there. Not methods: `print`, `panic`, `assert`, `assert_eq`, `args`, `read_line`, `read_input`, and `read_file`, `write_file`, and `env`, which `@allow` checks by name; a built-in whose first parameter does not accept the value (`n.push(1)`); and a name the program declares as a function or a type, which is then not the built-in anywhere (`SFR-E0040`, whose fix is the plain call when the name is a function). A file reached only through an import alias or an import list keeps its own namespace (v0.53), so a `len` it declares takes the plain name `len` inside that file only and does not take the method form away. The functions of the prelude (`map`, `filter`, `count`, ...) are functions, not built-ins, and have no method form. The formatter keeps what was written.

**4. A function without `-> type` returns nothing.** `post(totals: &mut Map[string, int], p: &Payment) { ... }` is a function, a method, or a trait's method (with or without a default body) declared without a result. Its body may end without `return`, and may leave early with a bare `return`. Its call is a statement on a line of its own; using the call as a value, or naming the function as a value, is `SFR-E0101`. `return value` inside it, and a bare `return` in a function declared with `-> type` or in a closure, are `SFR-E0102`. A function type always names a result (`fn(int) -> int`), and a closure always has a value. A built-in never returns nothing: `push` still returns the new length.

**5. A final `return` or `panic` after every path has returned.** A statement that is itself only `return ...` or `panic(...)`, written after every path through the block has already returned or panicked (a last `return 0` after an `if` / `else` that returns in both branches), is accepted without a diagnostic. It never runs; it is still type-checked. Any other statement there is `SFR-E0017`, and so is any statement after `break` or `continue`.

**6. Arguments are evaluated before a `&mut` first argument is used.** When a call's first argument, or its method's receiver, is a `&mut` loan of `x`, a later argument may read `x` into a value of its own: `m.insert(k, m.get(k).unwrap_or(zero) + v)`, `xs.push(xs.len())`, `push(&mut xs, xs[0])`, `acct.deposit(acct.fee())`. Every argument is evaluated before the callee runs, and a read is finished when its argument is. The other way round is refused, for built-ins too: in `xs.contains(xs.pop())` the array is read first and changed after, so `contains` would answer for the array as it was; write `changed := xs.pop()` first. Still `SFR-E0035`: a move of `x`, a second `&mut`, a borrow of `x` that is itself passed to the call (`f(&mut x, &x)`), a borrow a nested call returns, a closure that changes `x`, and any other mention when the `&mut` loan is not the first argument. See `memory-safety.md`.

**7. `&x` as an argument of a built-in that reads it.** `len(&key)`, `contains(&xs, v)`, `slice(&xs, 0, 2)`, `join(&parts, ",")`, and the other built-ins that only read their arguments take `&place` and read the place, so `for i in 0..len(&key)` is accepted wherever a call may be written. `&mut place` there is `SFR-E0032`, and so is a borrow where the value would be kept (`push(&mut rows, &row)`, `echo(&x)`, `[&x]`).

**8. Reading a struct out of a borrowed list** is still `SFR-E0029`: `t := plan.tiers[i]` would move the element out. Its fix now offers both `t := &plan.tiers[i]`, a borrow that reads it in place, and `t := clone(plan.tiers[i])`.

**Decision record: functions without a result.** `function` is a core form (see `CONTRIBUTING.md`), so the change is written down. Until v0.71 every function declared `-> type`; a function that only changes what it is lent had to invent a result (`-> int` and `return 0`), and models wrote the declaration without one in 3 of 100 first attempts of the benchmark. The form is additive: `name(params) {` was a syntax error, so no program changes meaning. The alternatives were a written unit type (`-> ()` or `-> nothing`), which adds a type that can be stored, passed, and compared for no use, and making such a function return `int` 0, which lets a caller read a value nobody meant. "Returns nothing" is held inside the compiler as the tuple of no elements, which cannot be written as a type or a value; the type checker refuses every use of it, so no binding, element, or type argument has that type, and the interpreter drops it where the call statement ends.

## Contracts (v0.74)

A contract is a rule written in a declaration and checked while the program runs: the body under it cannot break the rule without the program stopping there. A function, a method, or a trait method takes `requires` and `ensures` clauses between its return type and its body, any number of them, each a `bool` expression. A struct takes `invariant` clauses after its fields.

```sfr
payment_plan(total: money, instalments: int) -> [money]
    requires instalments > 0
    requires sign(total) >= 0
    ensures len(result) == instalments
    ensures sum(result) == total
{
    return split(total, instalments, Leftover.Spread)
}

struct Line {
    account: string,
    debit: money,
    credit: money
    invariant sign(debit) >= 0 && sign(credit) >= 0
    invariant sign(debit) == 0 || sign(credit) == 0
}
```

The formatter writes one clause per line, a function's clauses one level in and its `{` on a line of its own, a struct's invariants after its last field, which takes no comma. The parser also takes a clause on the header's line and the `{` after the last clause. A function without clauses is written as before, with `{` on the header's line.

- **`requires cond`** is checked when the function is called, before its body runs, with the parameters in scope. The clauses run in the order written.
- **`ensures cond`** is checked at every `return`, also one made by `?`, before the value reaches the caller. `result` names the returned value. A parameter passed by value names the value the caller passed, even when the body has moved it away or declared a local of the same name: the interpreter keeps a copy made on entry of each such parameter that an `ensures` names, a deep copy for an array, a map, or a struct (its cost is the size of that value, once per call; take the parameter as `&T` and nothing is copied). A `&T` parameter is the value it lends, which the function cannot change. A `&mut T` parameter is the value as the function leaves it, which is what the caller sees; there is no way to name its value on entry (no `old(...)`).
- A **function without a result** (declared without `-> type`, v0.72) takes clauses too, on the header's line or on the lines after it. A `requires` is checked as for any function. An `ensures` names the parameters only, never `result` (`SFR-E0101`), and is checked whenever the function ends: at a bare `return` and at the end of its body, where a broken one points at the body's closing `}` (`` `record` ended without meeting `ensures len(xs) > 0` ``).
- A built-in may be written **as a method** in a clause as in a body (v0.72): `ensures result.len() == n` and `ensures result.sum() == total` are `len(result)` and `sum(result)`, which read `result`. A place passed where a parameter is `&T` is lent (v0.72), so `ensures balanced(result)` with `balanced(lines: &[Line])` reads `result` and does not move it.
- For a function that returns **`Result[T, E]`**, an `ensures` is checked only when it returns `Ok`, and `result` is the `T` inside. An `Err` is returned as it is. Any other return type is checked whole, an `Option` included.
- **`invariant cond`** is checked whenever a value of the struct is built, by a literal or by `Name(field: v, ..base)`, a constant's value and a literal with default fields included, and after every assignment to a field of the struct or to anything inside one (`a.balance = v`, `book[0].lines[1].debit = v`, also through a `&mut` parameter, a `&mut` loop, and a closure), for every struct the place is inside, the innermost first. The clause sees the struct's fields by name, and nothing else. An assignment is checked at once, so fields that only hold together change in one step, with a new literal: `e = Entry(debits: d, credits: c, ..e)`.
- A clause that does not hold **stops the program** with `SFR-E0105`. It is not a value and cannot be caught; output written before it is kept. **Contracts are always checked.** There is no flag, build mode, or declaration that turns them off, on purpose: a rule that can be switched off is not one a reviewer can rely on.
- A clause **only reads**. It cannot assign, lend anything as `&mut`, move a parameter, a field, or `result` (lend it, `&xs`, or read a part), do input or output itself or through a declared function it calls, use a function value it was given, or reach a function that calls a function value other than its own parameter, such as a closure kept in a field (`SFR-E0106`). Calls of other declared functions and of the built-ins that only compute are allowed, closures written in the clause too (`all(&result, fn(p) { sign(p) >= 0 })`). A clause sees the parameters (and `result`), never the body's locals. `return` is not allowed in one, and a `?` that fails stops the program (`SFR-E0050`), as in `main`. If a clause itself stops, with a division by zero or an index out of bounds, that error is reported, and its message says which clause was being checked.
- Because an invariant is checked at an assignment, a part of a struct that has one **cannot be lent as `&mut`** (`push(&mut entry.lines, x)`, `for line in &mut entry.lines`, `entry.index.insert(k, v)`): a change through the loan would not be checked (`SFR-E0106`). Assign the field whole, or build a new value. The whole struct may be lent.
- **A clause means what it says.** The built-in functions and the prelude's functions and methods a clause calls (`sum`, `sign`, `len`, `all`, `map`, `is_some`, ...) cannot be declared again by the program (`SFR-E0007`), and a clause in a library imported with an alias never resolves a name to an item of the importing program (`SFR-E0006`). What a clause calls beyond those, a declared function, a method of a program type, an `impl` of a trait method, is code a reviewer reads with the clause.
- A constant whose value is a struct with an invariant is built after every constant the invariant reads, itself or through the functions it calls, wherever they are declared. An invariant that reads the constant being built is `SFR-E0062`.
- `requires`, `ensures`, `invariant`, and `result` are **not keywords**. `requires` and `ensures` start a clause only between a return type and a body, `invariant` only at the start of a line among a struct's fields (`invariant: bool` is a field), and `result` names the returned value only inside `ensures`. Everywhere else they are ordinary names, so a function `requires(n)`, a local `result`, and a field `invariant` keep working. In a trait, a line `requires(self: &Self) -> bool` after a method without a body is the next method, not a clause: no expression starts with `(name:` or `()`. A parameter named `result` in a function that has an `ensures` is `SFR-E0007`.

A **trait method's clauses** belong to every `impl` of it. They are checked once, in the trait, where `Self` is opaque and the trait's own methods can be called on it; each `impl` method then checks them before its own, on every call, whether the method is called on a value, through a bound, or on a `dyn` value, and for a default method an `impl` leaves out too. An `impl` may add `ensures` clauses of its own (it may promise more), never a `requires` (it may not ask for more), and it names its parameters as the trait does, since the inherited clauses are written with those names (`SFR-E0106`). A closure has no clauses; a declared function used as a value keeps its own, wherever it is called from.

Contracts are checked while the program runs, not proved before it runs: a rule that some input breaks is found when that input arrives, and then stops the program. There is no `old(expr)` beyond the parameters as they were on entry, no loop invariant, and no clause on a closure, on `main`, on a `test`, or on an enum's variant (give the variant a struct with an invariant as its field).

`examples/contracts.sfr` has three rules of accounting written this way, and `docs/contracts.md` explains how to choose them.

## Secret values (v0.76)

```sfr
@allow(reveal)

struct Payment {
    customer: string,
    account: secret[string]
}

main {
    p := Payment(customer: "ACME", account: secret("DE89370400440532013000"))
    echo(mask(p.account, 4))            // ****3000
    echo(redact(p))                     // Payment(customer: "ACME", account: <secret>)
    echo(len(reveal(p.account)))        // 22: this file declares `@allow(reveal)`
}
```

`secret[T]` is a built-in type with one type argument, written as `money[EUR]` and `Map[K, V]` are: `T` is any type but a borrow or a secret. A program cannot declare a struct, an enum, a trait, or a type parameter named `secret`, nor a function named `secret`, `reveal`, `mask`, `redact`, or `env_secret` (`SFR-E0007`). `@allow(reveal)` is a top-level declaration like `@allow(read)`, takes nothing after `reveal` (`@allow(reveal: "x")` is `SFR-E0005`), and is required in every file that calls `reveal`. No core form changed: the type is a type with an argument, the calls are calls of built-ins, and the declaration is one more kind of `@allow`. What a secret allows, the table of what it refuses (`SFR-E0117`), and the rules of `@allow(reveal)` (`SFR-E0118`) and `mask` (`SFR-E0119`) are in `secrets.md`.

## Typed JSON (v0.77)

```sfr
struct Line {
    account: string,
    amount: money[EUR],
    note: Option[string]
}

main {
    line := Line.from_json("\{\"account\": \"1000\", \"amount\": \{\"amount\": \"19.99\", \"currency\": \"EUR\"\}\}")?
    lines: [Line] := from_json("[]")?
    echo(to_json(line))             (* {"account":"1000","amount":{"amount":"19.99","currency":"EUR"},"note":null} *)
    echo(line.to_json_numbers())    (* ... "amount":{"amount":19.99,"currency":"EUR"} ... *)
}
```

There is no new syntax. `from_json`, `to_json`, and `to_json_numbers` are built-in functions, and `docs/json.md` has every rule; in short:

- **`T.from_json(text)`**, for a struct or an enum `T`, and **`from_json(text)`**, for any type, read `text` as one JSON document of that type and return `Result[T, string]`. The plain form takes `T` from the declared type of the place its result goes, as `Option.None` takes its type argument: a local with a written type, also through `?` (`xs: [Line] := from_json(text)?`), a `return`, an argument of a function that declares the parameter, a field of a struct literal. Where nothing names the type it is `SFR-E0048`. `T.from_json` is written like an associated function and is the built-in; it takes its type arguments, for a generic `T`, from the place too.
- **Reading is strict and exact.** An unknown field, a missing field (unless its type is an `Option`, or the struct declares a default), a key written twice, `null` where no `Option` is, a value of another kind, an amount finer than its currency's minor unit or in another currency than the type names, a day the calendar does not have, text after the document, and anything RFC 8259 does not allow are an `Err` that names the path, the line, and the column. A `decimal` and an amount are read from the digits, never through a float. A decoded struct that breaks one of its invariants (v0.74) is an `Err` too.
- **`to_json(v)`** and **`to_json_numbers(v)`** write a value of any type that is data as one line, the fields in declared order. They read `v`, and may be written as methods, `v.to_json()`. `T.from_json(to_json(v))` is `Ok(v)`.
- **What JSON cannot carry** is `SFR-E0114`, before the program runs: a function, a `dyn` value, a type parameter, a `range`, a map whose keys are not `string` or `date`, an `Option` straight inside an `Option`.
- **The names are reserved** beyond the rule for every built-in: nothing a program declares may be named `from_json`, `to_json`, or `to_json_numbers` (`SFR-E0007`), not a function, a method, an associated function, a trait method, or a field that holds a function, not a local, a parameter, a loop's or a pattern's name, a constant, a type, a trait, a type parameter, or a variant, and no import brings anything in under one (`SFR-E0085`, `SFR-E0078`). A field that is data may. Like every built-in, they are not function values (`SFR-E0010`) and not constant expressions (`SFR-E0062`), and a `string` literal that holds JSON escapes `"`, `{`, and `}`.
- **A `Result` is never what the bare form decodes**: `return from_json(t)?` in a function that returns `Result[A, string]` is `SFR-E0048`, whose fix is `return from_json(t)` or `decoded: A := from_json(t)?`. A `Result` inside a declared type is an enum like any other.
- **Secret values (v0.76).** A field declared `secret[T]` is read as a `T` and is a secret on arrival; an error inside it shows `<secret>`. A value whose type holds a secret is never written: `to_json` and `to_json_numbers` of it are `SFR-E0117`.

## Databases (v0.86)

There is no new syntax. `db_query`, `db_query_one`, `db_query_optional`, and `db_execute` are built-in functions that take any number of values after the SQL, `db_transaction` is a function of the prelude, and `docs/databases.md` has every rule.

## Approvals (v0.87)

There is no new syntax. `require_approval`, `expect_approved`, and `expect_denied` are built-in functions that return nothing, and `docs/approvals.md` has every rule.

## What v0.91 leaves out

The grammar has no closures that keep a change to what they capture beyond one call (v0.62 allows it for a closure passed straight to a call), no closures without a result and no function types without one (a declared function may have none since v0.72), no implicit `&mut` and no lending of a value without a name (v0.72 lends a place where `&T` is wanted), no method form of the prelude's functions (`xs.map(f)`; v0.72 gives the built-ins one), no explicit capture lists, no bound methods of a receiver that is not a local or fields of one (`make().dist2`, `points[0].dist2`; v0.65), no bare `Some`, `Ok`, or `Err` (a variant is named through its enum), no generic closures, no downcasting of a trait object (`dyn Trait`, v0.56) and no conversion of a container of values to one of trait objects, no associated functions in traits, no traits for arrays or maps, no generic traits or generic trait methods, no bounds on structs or enums, no traits for built-in types (`int`, `string`, arrays, maps), no explicit type arguments at a call, no inherent methods on built-in types, no patterns in `for` or `:=` that may not match (no literal or range patterns, variants of an enum with several, or-patterns, or `@` bindings there; struct patterns are v0.66), no `..` in struct or variant patterns (a field left out already matches anything), no positional patterns but a name alone or `_` for the one field of a variant (`Some(d)`, v0.81; `Some(Some(x))` is written `Some(value: Some(x))`), no constants or computed values in patterns (`LIMIT..`, `1 + 1`), no range patterns on anything but `int`s, no parentheses to group alternatives (`n @ (1 | 2)`; write `n @ 1 | 2`), no open ranges as values (`..5` is a pattern only), no ranges of anything but `int`s, no ranges as map keys or set values, no traits for `range`, no sets of anything but `int`, `string`, or `date` values, no constants inside blocks or computed by calls, no stored references, no lifetime annotations, no regions, no capabilities but files, environment variables, arguments, and standard input (`@allow`, v0.52, v0.67, v0.79), no decimals with more than 18 places or arbitrary precision, no money literals or money constants, no currencies beyond the fixed table, no exchange rates, no date literals or date constants, no times of day, time zones, or durations, no holidays or business-day calendars, no clock (`today()`), no constants inside blocks or computed by calls, no stored references, no lifetime annotations, no regions, no capabilities but files, environment variables, arguments, and standard input (`@allow`, v0.52, v0.67, v0.79), no decimals with more than 18 places or arbitrary precision, no money literals or money constants, no currencies beyond the fixed table, no exchange rates, no 32-bit or unsigned numbers, no private fields and methods (aliases and `pub` are v0.53; single names and re-exports, v0.60), no re-exports of a whole file or an alias, no wildcard imports (`(*)`), no packages but local ones (v0.59: no registry, no network, no version requirements), no test fixtures or benchmarks, no entry a host calls but a top-level function marked `@entry` (v0.78: no methods, no functions of imported files, no positional arguments), and no concurrency. Those are described in `roadmap.md` and are not hidden syntax. Contracts (v0.74) are checked while the program runs and never proved before it runs; "Contracts" lists what they leave out (`old(expr)`, loop invariants, and clauses on closures, `main`, tests, and enum variants).
