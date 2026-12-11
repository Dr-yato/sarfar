# SARFAR types (v0.2, extended with borrow types in v0.4 to v0.7 structs in v0.12, enums in v0.13, methods in v0.14, and generics in v0.16, `?` in v0.17, maps in v0.19, `if` / `match` expressions in v0.22, traits in v0.23, function types in v0.25, `float` in v0.26, default trait methods in v0.29, `decimal` in v0.30, tuples in v0.32, tuple patterns in v0.37, and or-, range, and `@` patterns in v0.42)

The type pass is `crates/sarfarc/src/types.rs`. `sarfar check` and `sarfar run` both run it after a clean parse and before any execution. A program with a type, name, or structure diagnostic does not start, and `run` leaves stdout empty.

Every expression receives a type. The library records those types in postorder on `TypeCheck::expr_types` (a node after its children). `Type::Error` is poison: it stops a cascade after a diagnostic, and it is not a type you can write in source.

Human text and `--output json` are two views of the same diagnostic. Type failures fill `expected_type` and `actual_type`.

## Kinds

| Type | Meaning |
| --- | --- |
| `int` | Signed 64-bit integer |
| `float` | 64-bit binary floating point, always finite (v0.26). Copied |
| `decimal` | Exact base 10, up to 18 places (v0.30). Copied |
| `string` | Unicode scalars |
| `bool` | `true` or `false` |
| `[T]` | Homogeneous array of `T`, including `[[int]]` |
| `Name`, `Name[T, ...]` | A declared struct (v0.12) or enum (v0.13), with its type arguments (v0.16). Two such types are equal when their names and type arguments are equal |
| `Map[K, V]` | A map with `int` or `string` keys (v0.19). Moved, never copied |
| `Set[T]` | A set of `int` or `string` values, kept in order (v0.38). Moved, never copied |
| `T` | A type parameter, inside the generic item that declares it (v0.16). Opaque: moved, borrowed, compared with `==`, printed. Never a borrow |
| `(A, B, ...)` | A tuple of two or more values (v0.32). Moved, like a struct; `t.0` reads an element. Taken apart by tuple patterns (v0.37) |
| `fn(A, B) -> R` | A function value (v0.25): a declared function or a closure. Copied, never moved. A parameter may be a whole borrow; the result holds none. Two function types are equal when their parameter and result types are |
| `&T`, `&mut T` | A borrow of a `T`. Only as the whole type of a function parameter (v0.4), return type (v0.6), or local (v0.7). A `for` loop over `&xs` / `&mut xs` gives its variable `&T` / `&mut T` |
| `Error` | Internal only, after a diagnostic |

### Borrow types

A parameter `p: &T` or `p: &mut T` reads as a `T`: `p + 1`, `p[i]`, `p == q`, `"{p}"`, and `clone(p)` type-check as if `p` were a `T`. The argument must be written as a borrow of the same kind: `&x` for `&T`, `&mut x` for `&mut T`. Passing an owned `x` where `&T` is expected is `SFR-E0008`, and its suggested fix spells out `&x`. `&mut x` also needs `x` to be `mut` or a `&mut` parameter (`SFR-E0033`). `len(x)` (v0.8) takes an array or a string (or a borrow of one) and has type `int`. v0.10 adds `contains(xs: [T], v: T) -> bool`, `slice(x, int, int)` with the type of `x` for an array or string, `push(&mut [T], T) -> int`, and `pop(&mut [T]) -> T`. See the built-in table in `docs/grammar.md`.

A call to a function returning `&T` has type `T` where it is read, and `&T` where it is passed straight to a `&T` parameter, returned again, or bound with `:=` and no annotation (a borrow local). Placement rules are `SFR-E0031` and `SFR-E0032`; move and aliasing rules are in `docs/memory-safety.md`.

Arithmetic (`+ - * / %`), unary `-`, and ordered comparison take two operands of one numeric type, `int`, `float` (v0.26), or `decimal` (v0.30); the left operand decides, and the right is checked against it. `abs`, `min`, `max`, and `pow` take arguments of one numeric type and return it. There is no implicit conversion between `int`, `float`, and `decimal`; `to_decimal` goes from `int` to `decimal`, and `to_float` and `to_int` also take a `decimal`. Between `int` and `float`: `to_float` and `to_int` are the only way across, and a mismatch between the two is `SFR-E0008` with that conversion as the suggested fix.

There is no implicit conversion between `int`, `string`, and `bool`. The one exception is string interpolation: `"n {expr}"` is a `string`, and `expr` keeps its own type. The interpreter prints that value inside the string. It does not change the type of `+` or of a binding.

## Inference and the annotation boundary

A local without a type takes the type of its initializer:

```sfr
name := "SARFAR"    (* string *)
mut n := 1          (* int *)
```

An explicit type is checked against the initializer (`SFR-E0008` if they differ):

```sfr
flag: bool := true
xs: [int] := []
```

A top-level constant (v0.36) is typed the same way: `const LIMIT := 10` is an `int`, and `const NONE: Option[int] := Option.None` checks its value against the written type.

Function parameters and the return type are written by the programmer. They are not inferred. The body is checked against that signature. `return` on every path must have the declared return type (`SFR-E0008` when a returned expression has the wrong type, `SFR-E0015` when a path does not return). `repeat` and `for` are not treated as always returning.

`main` has no parameters and no return type. `return` in `main` is `SFR-E0016`.

## Expressions

| Expression | Type |
| --- | --- |
| Integer literal | `int` |
| `true` / `false` | `bool` |
| String, including interpolation | `string` |
| Name | The binding's type. A function used as a value is `SFR-E0010` |
| `- expr` | `int`. The operand must be `int` |
| `! expr` | `bool`. The operand must be `bool` (`SFR-E0008`) |
| `+ - * / %` | `int`. Both operands must be `int` (`SFR-E0008`). `+` on two `string`s is `string` (v0.15); the left operand decides which |
| `&&` `\|\|` | `bool`. Both operands must be `bool` (`SFR-E0008`). Both sides are typechecked; only execution short-circuits |
| `==` `!=` | `bool` when both sides have the same type, including arrays. Otherwise `SFR-E0008` |
| `< <= > >=` | `bool` for two `int`s or two `string`s. Anything else is `SFR-E0008`. Comparisons do not chain |
| `f(args)` | The function's return type. Arity is `SFR-E0009`. Each argument is checked against the parameter type |
| `a[i]` | The element type. `a` must be an array (`SFR-E0011`) and `i` must be `int` (`SFR-E0008`) |
| `clone(expr)` | The type of `expr`. This is a copy for the move checker; the type pass only checks `expr` |
| `[e, ...]` | `[T]` where every element has the same `T`. A later element that differs is `SFR-E0008` |
| `e.f` | The type of field `f`. `e` must be a struct, or a borrow of one (`SFR-E0040`) |
| `Name(f: e, ...)` | `Name`. Every declared field once, each `e` checked against its field's type (`SFR-E0041`, `SFR-E0008`) |
| `E.V` | `E`, for a variant `V` of enum `E` without fields (`SFR-E0040`, `SFR-E0041`) |
| `E.V(f: e, ...)` | `E`. The variant's fields, checked like a struct literal |
| `v.m(a, ...)` | Return type of method `m` of `v`'s struct or enum. Typed as `T.m(&v, a, ...)`, `T.m(&mut v, a, ...)`, or `T.m(v, a, ...)` by the `self` type, then rewritten into that call for the later passes (v0.14) |
| `T.f(a, ...)` | Return type of the associated function `f` of `T` |
| `e?` | `T` for `e: Option[T]` or `e: Result[T, E]`. The enclosing function must return `Option[...]`, or `Result[..., E]` (`SFR-E0049`); `main` accepts any (v0.17) |
| `{k: v, ...}` | `Map[K, V]` from the entries or the expected type. Keys `int` or `string`; `{}` needs an expected type (`SFR-E0048`) |
| `{a, b, ...}` | `Set[T]` from the values or the expected type (v0.38). Values `int` or `string`; `{}` is an empty set where a `Set` is expected |
| `if c { a } else { b }` | The common type of the branches. `c` must be `bool` (`SFR-E0026`), a missing `else` or a branch without a value is `SFR-E0052`, and a branch of a different type is `SFR-E0008` (v0.22) |
| `match e { ... }` | The common type of the arms, with the same arm and exhaustiveness rules as the statement (`SFR-E0043`, `SFR-E0044`). Arms that end in `return` yield no value and fit any type (v0.22) |
| `[]` | The element type from the expected context, such as `xs: [int] := []` or a parameter of type `[int]`. With no expected array type, `SFR-E0018` |

## Statements

| Statement | Rule |
| --- | --- |
| `if cond` | `cond` must be `bool` (`SFR-E0026`) |
| `repeat count` | `count` must be `int` (`SFR-E0027`). A negative value is runtime `SFR-E0022` |
| `for x in expr` | `expr` must be an array (`SFR-E0011`). `x` is an immutable binding of the element type |
| `for (a, b) in expr` | The element must be a tuple of that many elements (`SFR-E0008`). Each name is an immutable binding of its element's owned type, also over `&expr` (v0.37). Elements are names, `_`, and tuple patterns; a literal, range, variant, or-pattern, or `name @` there is `SFR-E0043` |
| `(a, (b, _)) := expr` | `expr` must be a tuple of that shape (`SFR-E0008`). Each name gets its element's type; `_` binds nothing (v0.32, nested in v0.37). The elements are limited as in `for` |
| `name = expr` | `name` must be a `mut` binding (`SFR-E0012`) and `expr` must have that binding's type |
| `name[i] = expr` | `name` must be a `mut` array. `i` is `int`. `expr` is the element type |
| `name.f... = expr` | Any mix of `[i]` and `.f` after a `mut` name or a `&mut` borrow. Each step must fit the type at that level (`SFR-E0011`, `SFR-E0040`). `expr` has the innermost type |
| `echo(expr)` | `expr` may be any type |
| `match e { ... }` | `e` is an enum or a borrow of one, an `int`, `string`, or `bool` (v0.27), or a tuple (v0.37). Arm bindings have the owned field or element type; a name arm or a `name @` binding (v0.42) has the owned type of the value it binds. Range patterns (v0.42) need an `int` value and `int` literal bounds (`SFR-E0043`). The alternatives of an or-pattern (v0.42) bind the same names at the same types (`SFR-E0065`), also inside tuple patterns. Exhaustive unless `else` (`SFR-E0043`, `SFR-E0044`) |
| Expression statement | The expression is typechecked and its value is discarded. A call still has to typecheck |

### Branch types (v0.22)

The branches of an `if` or `match` used as a value are checked one after another against one type. If the expression has an expected type (a binding annotation, a parameter, a returned value), that is the type. Otherwise the first branch that yields a value sets it, so later branches must match it, and an empty `[]` in a later branch takes its type from the first. A branch that always returns has no type and is skipped. A borrow is never the value: a branch reads as the owned type, and `&x` inside one is `SFR-E0032`.

### Traits and bounds (v0.23)

A `trait` declares method signatures written with `Self`. `impl Trait for Type` is checked against them with `Self` replaced by the type: every method present (`SFR-E0054`), none extra (`SFR-E0055`), each with the trait's parameter and return types (`SFR-E0056`). A type implements a trait only through such an `impl`, and only a struct or enum can. `Type` here is a type constructor: `impl Describe for Bag` covers `Bag[int]` and `Bag[string]` alike.

A bound `[T: Trait]` is recorded with the function's signature. At a call, once type arguments are inferred, each bounded parameter's argument must implement its traits (`SFR-E0057`): a struct or enum with an `impl`, or a type parameter of the caller that has the same bound. Inside the function, `T` is still opaque, but `x.m()` for `x: T` or `x: &T` finds `m` in the traits `T` is bounded by. It is checked as the plain call `Trait.m(receiver, args)`, where `Trait.m` has the trait's signature and `Self` is one more parameter that the receiver's type fixes, so argument types, the result type, and the way `self` is lent all come from the trait. The result is the substituted return type; `-> Self` gives `T`.

A trait method with a body (v0.29) is checked once as the generic function `[Self: Trait](params) -> ret`, so inside it `Self` is a type parameter with the trait as its only bound. An impl that leaves the method out gets a method `Type.name` that calls that function with `Self` as the type, and lowering copies the default for each such type. `int`, `float`, `string`, and `bool` may be the type of a trait impl; their methods are `int.name` and so on, found from the receiver's type like a struct's.

Method resolution on a value of a known struct or enum type is unchanged from v0.14: `Type.name`, whether the method came from a plain `impl` or from a trait impl. A trait is not a type, so it cannot be written where a type is expected (`SFR-E0039`).

After checking, the interpreter's program is built by [`types/lower.rs`](../crates/sarfarc/src/types/lower.rs): every function with bounds is copied for each list of type arguments it is called with, starting from `main` and the functions without bounds, and in a copy each call through a bound is renamed to `Type.method` for the type that copy was made for. The move checker reads the program before this step, on the generic function as written.

### Function types (v0.25)

A closure `fn(x: int) -> int { ... }` has the type its signature spells, `fn(int) -> int`; its body is checked like a function body whose last expression, if any, must have the return type. A declared, non-generic function named without a call has its signature's type. A call checks each argument against the parameter type, lending as the parameter says, and has the result type. Function types take part in inference like any other type: `apply_twice[T](f: fn(T) -> T, x: T)` learns `T` from either argument, and `map(&nums, fn(n: int) -> string { ... })` gives `[string]`. A type argument may be a function type, including one with a borrow parameter, since a function value holds no loan.

Inside a closure, an outer binding the body uses is recorded as a capture and reads as immutable. A capture of a borrow is `SFR-E0060`. `==` and `!=` on a function type, and `assert_eq` or `contains` with one, are `SFR-E0008`.

## What this pass does not do

Moves are a separate pass, after this one, described in `docs/memory-safety.md`. This pass does not accept or reject a use after move. No borrowing and no regions. No decimal type. No overloading. Closures arrived in v0.25, with written parameter and return types. Generics arrived in v0.16, and bounds on type parameters in v0.23: a type parameter supports what every type supports, plus the methods of its bounds. Type arguments are inferred by unification at calls, struct and variant literals, and from the expected type (`SFR-E0048` when they cannot be).

## Type names (v0.12)

Every type written in source, in a parameter, a return type, a local's annotation, or a struct or variant field, is resolved against the declared structs and enums. An unknown name is `SFR-E0039`, reported once, and the type becomes `Error` so it does not cascade. A struct field may name a struct declared later in the file. A borrow type inside a struct field is `SFR-E0031`: references cannot be stored in data structures. Those are later phases in `docs/roadmap.md`.
