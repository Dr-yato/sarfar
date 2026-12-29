# SARFAR types (v0.2, extended with borrow types in v0.4 to v0.7 structs in v0.12, enums in v0.13, methods in v0.14, and generics in v0.16, `?` in v0.17, maps in v0.19, `if` / `match` expressions in v0.22, traits in v0.23, function types in v0.25, `float` in v0.26, default trait methods in v0.29, `decimal` in v0.30, tuples in v0.32, tuple patterns in v0.37, or-, range, and `@` patterns in v0.42, closures with inferred signatures in v0.45, `money` in v0.46, trait objects in v0.56, `range` in v0.58, closures that change their captures in v0.62, and struct patterns in v0.66)

The type pass is `crates/sarfarc/src/types.rs`. `sarfar check` and `sarfar run` both run it after a clean parse and before any execution. A program with a type, name, or structure diagnostic does not start, and `run` leaves stdout empty.

Every expression receives a type. The library records those types in postorder on `TypeCheck::expr_types` (a node after its children). `Type::Error` is poison: it stops a cascade after a diagnostic, and it is not a type you can write in source.

Human text and `--output json` are two views of the same diagnostic. Type failures fill `expected_type` and `actual_type`.

## Kinds

| Type | Meaning |
| --- | --- |
| `int` | Signed 64-bit integer |
| `float` | 64-bit binary floating point, always finite (v0.26). Copied |
| `decimal` | Exact base 10, up to 18 places (v0.30). Copied |
| `money` | An exact amount in one currency of a fixed table (v0.46). Copied. The currency is part of the value, not of the type. Arithmetic that rounds names its `Rounding` (v0.70) |
| `money[EUR]` | An amount that is always in the currency named, one code of the table (v0.75). Copied. A different type from `money` and from `money[USD]`; see "The currency in the type" |
| `date` | A calendar day, 0001-01-01 to 9999-12-31 (v0.73). Copied. Compared and ordered by the calendar; a map key and a set value. Not a number: `+` and `-` on it are `SFR-E0104` |
| `string` | Unicode scalars. Copied (v0.68; moved before), like `int`: each copy is a separate value, so changing one never changes another |
| `bool` | `true` or `false` |
| `range` | The `int`s of `a..b` or `a..=b`, counted by a step (v0.58). Copied. Read-only fields `start`, `end`, and `step`, all `int` |
| `[T]` | Homogeneous array of `T`, including `[[int]]`. Moved, whatever `T` is, so `[string]` moves |
| `Name`, `Name[T, ...]` | A declared struct (v0.12) or enum (v0.13), with its type arguments (v0.16). Two such types are equal when their names and type arguments are equal |
| `Map[K, V]` | A map with `int` or `string` keys (v0.19), or `date` keys (v0.73). Moved, never copied |
| `Set[T]` | A set of `int` or `string` values, kept in order (v0.38), or `date` values (v0.73). Moved, never copied |
| `T` | A type parameter, inside the generic item that declares it (v0.16). Opaque: moved, borrowed, compared with `==`, printed. Never a borrow |
| `(A, B, ...)` | A tuple of two or more values (v0.32). Moved, like a struct; `t.0` reads an element. Taken apart by tuple patterns (v0.37) |
| `fn(A, B) -> R` | A function value (v0.25): a declared function or a closure. Copied, never moved. A parameter may be a whole borrow; the result holds none. Two function types are equal when their parameter and result types are |
| `dyn Trait`, `dyn A + B` | A trait object (v0.56): a value of any type that implements every trait named, found when the program runs. Moved, never copied, whatever the value behind it. Two such types are equal when they name the same traits, in any order. Not comparable, ordered, or a key |
| `&T`, `&mut T` | A borrow of a `T`. Only as the whole type of a function parameter (v0.4), return type (v0.6), or local (v0.7). A `for` loop over `&xs` / `&mut xs` gives its variable `&T` / `&mut T` |
| `Error` | Internal only, after a diagnostic |

### Borrow types

A parameter `p: &T` or `p: &mut T` reads as a `T`: `p + 1`, `p[i]`, `p == q`, `"{p}"`, and `clone(p)` type-check as if `p` were a `T`. The argument is a borrow of the same kind: `&x` for `&T`, `&mut x` for `&mut T`. Since v0.72 a place `x` of type `T` passed where `&T` is expected is lent as `&x` without the `&` written (a value without a name is still `SFR-E0008`); `&mut x` is always written, and passing an owned `x` where `&mut T` is expected is `SFR-E0008`, whose suggested fix spells out `&mut x`. `&mut x` also needs `x` to be `mut` or a `&mut` parameter (`SFR-E0033`). `len(x)` (v0.8) takes an array or a string (or a borrow of one) and has type `int`. v0.10 adds `contains(xs: [T], v: T) -> bool`, `slice(x, int, int)` with the type of `x` for an array or string, `push(&mut [T], T) -> int`, and `pop(&mut [T]) -> T`. See the built-in table in `docs/grammar.md`.

A call to a function returning `&T` has type `T` where it is read, and `&T` where it is passed straight to a `&T` parameter, returned again, or bound with `:=` and no annotation (a borrow local). Placement rules are `SFR-E0031` and `SFR-E0032`; move and aliasing rules are in `docs/memory-safety.md`.

Arithmetic (`+ - * / %`), unary `-`, and ordered comparison take two operands of one numeric type, `int`, `float` (v0.26), or `decimal` (v0.30); the left operand decides, and the right is checked against it. `abs`, `min`, and `max` take arguments of one numeric type and return it; `pow` takes two `int`s or two `float`s, and a `decimal` there is `SFR-E0008` (there is no decimal power). There is no implicit conversion between `int`, `float`, and `decimal`; `to_decimal` goes from `int` to `decimal`, and `to_float` and `to_int` also take a `decimal`. Between `int` and `float`: `to_float` and `to_int` are the only way across, and a mismatch between the two is `SFR-E0008` with that conversion as the suggested fix.

`money` (v0.46) has its own operator rules: `+` and `-` take two `money` values, `*` takes `money` and an `int` in either order, unary `-` and ordered comparison take `money`, and `abs`, `min`, `max`, and `sort` accept it. `money * money`, a number added to or compared with money, `/`, and `%` are `SFR-E0008`. Since v0.70 `money * decimal` is `SFR-E0097`, since it would round without saying how: see "Money arithmetic that says how it rounds" below. Which currency a plain `money` value has is only known at run time, so two currencies meeting is the run-time error `SFR-E0070`, not a type error; since v0.75 a type may name its currency, `money[EUR]`, and two that differ are the type error `SFR-E0107` (see "The currency in the type" below). `money` is written as a name, like `Map`, and resolves to the built-in type; declaring a struct, enum, trait, or constant named `money` is `SFR-E0007`; what follows it in brackets is one currency code (`money[int]` is `SFR-E0071`, and two codes are `SFR-E0048`). See "Money" in `grammar.md`.

`range` (v0.58) is the type of `a..b` and `a..=b`, whose bounds must be `int`s (`SFR-E0008`). `..` binds looser than `+` and `-` and tighter than comparisons. Two ranges compare with `==` and `!=`; ordered comparison, arithmetic, `min`, `max`, and `sort` do not take them (`SFR-E0008`). `len(r)` and `contains(r, n)` take a range as they take an array, and `step(r: range, n: int) -> range` and `to_array(r: range) -> [int]` take only ranges; a literal `0` step is `SFR-E0082`, and so is an open range, `..5` or `10..`, where a value goes. `r.start`, `r.end`, and `r.step` are `int`s that cannot be assigned (`SFR-E0012`) or lent (`SFR-E0032`); another field, or any method call, is `SFR-E0040`. `range` is written as a name, like `money`; declaring a struct, enum, trait, or constant named `range` is `SFR-E0007`, `range[...]` is `SFR-E0048`, and `impl ... for range` is `SFR-E0039`. A range is not a map key, a set value, or a `match` subject. See "Ranges as values and steps (v0.58)" in `grammar.md`.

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

Function parameters and the return type are written by the programmer. They are not inferred. A closure's may be (v0.45); see "Closures with inferred signatures" below. The body is checked against that signature. `return` on every path must have the declared return type (`SFR-E0008` when a returned expression has the wrong type, `SFR-E0015` when a path does not return). `repeat` and `for` are not treated as always returning.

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
| `T.m`, `T.f` | A function value (v0.50): `fn(&T, A, ...) -> R` for a method `m(self: &T, a: A, ...) -> R`, with the receiver first and its borrow kind kept, and `fn(A, ...) -> R` for an associated function. `T` is a struct, an enum (where no variant is named `m`), or, for the methods of trait impls, `int`, `float`, `string`, `bool`, or `money`. Unknown: `SFR-E0040`. See "Method values" below |
| `v.m` | A bound method (v0.65) when `m` is a method of `v`'s type and not a field: `fn(A, ...) -> R` for `m(self: ..., a: A, ...) -> R`, the parameters after `self`. `v` is a local or fields of one, else `SFR-E0091`. An associated function or a map's or set's method is `SFR-E0073`. See "Bound methods" below |
| `E.V` | For a variant with fields (v0.65), where a function type or nothing in particular is expected: `fn(F1, ...) -> E`, its fields in declared order. Where another type is expected, `SFR-E0041` |
| `e?` | `T` for `e: Option[T]` or `e: Result[T, E]`. The enclosing function must return `Option[...]`, or `Result[..., E]` (`SFR-E0049`); `main` accepts any (v0.17) |
| `{k: v, ...}` | `Map[K, V]` from the entries or the expected type. Keys `int` or `string`; `{}` needs an expected type (`SFR-E0048`) |
| `{a, b, ...}` | `Set[T]` from the values or the expected type (v0.38). Values `int` or `string`; `{}` is an empty set where a `Set` is expected |
| `if c { a } else { b }` | The common type of the branches. `c` must be `bool` (`SFR-E0026`), a missing `else` or a branch without a value is `SFR-E0052`, and a branch of a different type is `SFR-E0008` (v0.22) |
| `match e { ... }` | The common type of the arms, with the same arm and exhaustiveness rules as the statement (`SFR-E0043`, `SFR-E0044`). Arms that end in `return` yield no value and fit any type (v0.22) |
| `[]` | The element type from the expected context, such as `xs: [int] := []` or a parameter of type `[int]`. With no expected array type, `SFR-E0018` |
| `a..b`, `a..=b` | `range` (v0.58). Both bounds must be `int` (`SFR-E0008`). A missing bound is `SFR-E0082` |

## Statements

| Statement | Rule |
| --- | --- |
| `if cond` | `cond` must be `bool` (`SFR-E0026`) |
| `repeat count` | `count` must be `int` (`SFR-E0027`). A negative value is runtime `SFR-E0022` |
| `for x in expr` | `expr` must be an array (`SFR-E0011`). `x` is an immutable binding of the element type; since v0.72, when `expr` is a borrow or a place inside one, of `&T` for elements of type `T`, as over `&expr`. Over a `range` (v0.58), `x` is an `int`; two names, or `&mut`, over a range value are `SFR-E0011` |
| `for (a, b) in expr` | The element must be a tuple of that many elements (`SFR-E0008`). Each name is an immutable binding of its element's owned type, also over `&expr` (v0.37). Elements are names, `_`, tuple patterns, and struct patterns (v0.66); a literal, a range, or a variant of an enum with other variants there is `SFR-E0092` (v0.66; `SFR-E0043` before), and an or-pattern or `name @` is `SFR-E0043` |
| `for Point(x, y) in expr` | v0.66: the element must be that struct, or an enum whose one variant the pattern names (`SFR-E0043` otherwise). Each field named gets its field's owned type, immutable; a field left out is not bound. The parts are limited as in `for (a, b)` |
| `for k, v in m` | Over a map (v0.33): `k` is an immutable binding of the key type; `v` is the value type `V` over `m`, `&V` over `&m`, and, since v0.51, `&mut V` over `&mut m`, which can be assigned and lent as `&mut`. One name over `&mut m` (`for k in &mut m`), and a set looped over as `&mut s`, are `SFR-E0011` |
| `(a, (b, _)) := expr` | `expr` must be a tuple of that shape (`SFR-E0008`). Each name gets its element's type; `_` binds nothing (v0.32, nested in v0.37). The elements are limited as in `for` |
| `Point(x, y: b) := expr` | v0.66: `expr` must be that struct, or an enum value whose enum has only the variant named (a variant of an enum with others is `SFR-E0092`). Each name gets its field's type, all mutable with `mut`; a field left out is not bound. The fields are limited as in `for` |
| `name = expr` | `name` must be a `mut` binding (`SFR-E0012`) and `expr` must have that binding's type |
| `name[i] = expr` | `name` must be a `mut` array. `i` is `int`. `expr` is the element type |
| `name.f... = expr` | Any mix of `[i]` and `.f` after a `mut` name or a `&mut` borrow. Each step must fit the type at that level (`SFR-E0011`, `SFR-E0040`). `expr` has the innermost type |
| `echo(expr)` | `expr` may be any type |
| `match e { ... }` | `e` is an enum or a borrow of one, an `int`, `string`, or `bool` (v0.27), a tuple (v0.37), or a struct (v0.66), whose arms are `Point(field: pattern, ...)` with the struct's declared name (`SFR-E0043` for another name, a variant, or a literal arm), `Point` alone, a name, or `_`. Arm bindings have the owned field or element type; a name arm or a `name @` binding (v0.42) has the owned type of the value it binds. Range patterns (v0.42) need an `int` value and `int` literal bounds (`SFR-E0043`). The alternatives of an or-pattern (v0.42) bind the same names at the same types (`SFR-E0065`), also inside tuple patterns. Exhaustive unless `else` (`SFR-E0043`, `SFR-E0044`) |
| Expression statement | The expression is typechecked and its value is discarded. A call still has to typecheck. A `Result`, also inside of an `Option`, a tuple, an array, or a map, and a value that no call gives (`x == 4`, `-x`, `n + 1`), cannot be discarded (`SFR-E0139`, v0.92). The only place a call of a function that returns nothing may be written (v0.72) |
| `return` | `return expr` in a function declared with `-> type`: `expr` must have that type. A bare `return` in a function declared without `->` (v0.72). Either one in the other kind of function, and a bare `return` in a closure, is `SFR-E0102` |

### Branch types (v0.22)

The branches of an `if` or `match` used as a value are checked one after another against one type. If the expression has an expected type (a binding annotation, a parameter, a returned value), that is the type. Otherwise the first branch that yields a value sets it, so later branches must match it, and an empty `[]` in a later branch takes its type from the first. A branch that always returns has no type and is skipped. A borrow is never the value: a branch reads as the owned type, and `&x` inside one is `SFR-E0032`.

### Traits and bounds (v0.23)

A `trait` declares method signatures written with `Self`. `impl Trait for Type` is checked against them with `Self` replaced by the type: every method present (`SFR-E0054`), none extra (`SFR-E0055`), each with the trait's parameter and return types (`SFR-E0056`). A type implements a trait only through such an `impl`, and only a struct or enum can. `Type` here is a type constructor: `impl Describe for Bag` covers `Bag[int]` and `Bag[string]` alike.

A bound `[T: Trait]` is recorded with the function's signature. At a call, once type arguments are inferred, each bounded parameter's argument must implement its traits (`SFR-E0057`): a struct or enum with an `impl`, or a type parameter of the caller that has the same bound. Inside the function, `T` is still opaque, but `x.m()` for `x: T` or `x: &T` finds `m` in the traits `T` is bounded by. It is checked as the plain call `Trait.m(receiver, args)`, where `Trait.m` has the trait's signature and `Self` is one more parameter that the receiver's type fixes, so argument types, the result type, and the way `self` is lent all come from the trait. The result is the substituted return type; `-> Self` gives `T`.

A trait method with a body (v0.29) is checked once as the generic function `[Self: Trait](params) -> ret`, so inside it `Self` is a type parameter with the trait as its only bound. An impl that leaves the method out gets a method `Type.name` that calls that function with `Self` as the type, and lowering copies the default for each such type. `int`, `float`, `string`, and `bool` may be the type of a trait impl; their methods are `int.name` and so on, found from the receiver's type like a struct's.

Method resolution on a value of a known struct or enum type is unchanged from v0.14: `Type.name`, whether the method came from a plain `impl` or from a trait impl. A trait alone is not a type, so it cannot be written where a type is expected (`SFR-E0039`); `dyn Trait` is (v0.56, below).

After checking, the interpreter's program is built by [`types/lower.rs`](../crates/sarfarc/src/types/lower.rs): every function with bounds is copied for each list of type arguments it is called with, starting from `main` and the functions without bounds, and in a copy each call through a bound is renamed to `Type.method` for the type that copy was made for. The move checker reads the program before this step, on the generic function as written.

### Trait objects (v0.56)

`dyn Trait` resolves each name after `dyn` to a trait (`SFR-E0053` otherwise) that can be used this way (`SFR-E0079`): every method, defaults included, takes `self` first and mentions `Self` nowhere else. Which traits can be is computed from their declarations before any type is resolved. The resolved type holds the trait names sorted, so `dyn B + A` is `dyn A + B`.

**Conversion** is the one place where a value's type and the expected type may differ. When `check_expr` has an expected type `dyn T...` (or `&dyn T...`) and the expression's own type is not it, the expression is accepted if its type implements every trait named (a struct or enum with an `impl`, a built-in type with one, or a `dyn` that names them all), or for `&dyn`, if it is a `&` borrow of such a type. `&mut Circle` does not convert to `&mut dyn Shape`. The expression's own type is recorded at its span, and the expected `dyn` type is the result. Conversion is not structural: an array, map, `Option`, or tuple of `Circle` is not one of `dyn Shape`, so only an element or field written where the `dyn` is expected converts. An array literal whose first element sets the element type, and a later element of another type, is `SFR-E0008`; when the two types implement a common trait, the fix suggests the `[dyn Trait]` annotation, naming the local when the array initialises one.

**Methods.** `v.m(args)` for `v: dyn T...` (or a borrow of one) finds `m` in exactly one of the traits (`SFR-E0040` for none or several) and is checked as the plain call `Trait.m(receiver, args)`, as through a bound, with `Self` fixed to the `dyn` type. Lowering names the call `<dyn>.m`, which the interpreter resolves from the receiver's runtime type: a struct or variant value carries its type's name, and `int`, `float`, `string`, `bool`, and `money` are known by their kind. A bounded call whose type argument is a `dyn` lowers the same way. `v.f` on a `dyn` is `SFR-E0040`; `v.m` without a call is `SFR-E0073`.

**Bounds.** A `dyn` satisfies a bound on any trait it names. A bounded function called with a `dyn` type argument is copied for that type like any other.

**Comparisons and patterns.** `==`, `!=`, `contains`, and `assert_eq` reject a type that holds a `dyn` anywhere, through arrays, tuples, maps, type arguments, and the fields of structs and variants (`SFR-E0008`); ordering, map keys, and set values reject it as any unsupported type. A `match` whose subject is a `dyn`, and a pattern other than a name or `_` where the value is a `dyn`, are `SFR-E0080`.

### Function types (v0.25)

A closure `fn(x: int) -> int { ... }` has the type its signature spells, `fn(int) -> int`; its body is checked like a function body whose last expression, if any, must have the return type. A declared, non-generic function named without a call has its signature's type (and, since v0.50, may lend its borrow parameters or take type arguments from the expected type: see "Method values" below). A call checks each argument against the parameter type, lending as the parameter says, and has the result type. Function types take part in inference like any other type: `apply_twice[T](f: fn(T) -> T, x: T)` learns `T` from either argument, and `map(&nums, fn(n: int) -> string { ... })` gives `[string]`. A type argument may be a function type, including one with a borrow parameter, since a function value holds no loan.

Inside a closure, an outer binding the body uses is recorded as a capture and reads as immutable. A capture of a borrow is `SFR-E0060`. Since v0.62 the body may assign a capture, assign a part of it, or lend it as `&mut` when the outer binding is `mut`: the capture keeps its type, and the rewrite marks it as changed, which the move checker reads (only a closure passed straight to a call that only calls it may change a capture, `SFR-E0088`; see `memory-safety.md`). An outer binding that is not `mut` is `SFR-E0012` for an assignment and `SFR-E0033` for `&mut`, with a fix that declares it `mut`. The closure's function type is the same either way: a changing closure is a `fn(int) -> bool` like any other. `==` and `!=` on a function type, and `assert_eq` or `contains` with one, are `SFR-E0008`.

### Method values (v0.50)

`T.m` without a call is recorded as a reference to the function `T.m`, as `inc` is to `inc`, so a method value is a plain function value in every later pass. Its own type, the one hover shows, is the signature with `self` as the first parameter.

A function or method named as a value (a declared function, `T.m`, or `T.f`) is checked against the function type expected where it is named, if any, with two adaptations. Neither applies to a local or a closure, whose type is fixed.

1. **Type arguments.** When the function has type parameters, its own type is matched against the expected one: each parameter, then the result, and a part that does not match is skipped (the whole type is compared afterwards). A `&X` parameter against an expected owned parameter learns from `X`, as rule 2 will use it. A type argument that would be or hold a borrow, or that is not fully known, does not count. When every type parameter is fixed, the function has its type with those arguments; otherwise it is `SFR-E0010`, naming the type parameters nothing fixed, and so it is with no expected type at all (`f := same`). An argument of a generic call is checked against the parameter type with the type parameters known so far, the unknown parts left open, and then teaches the call's type parameters like any argument, so `map(&pairs, Pair.swap)` fixes `T` from `&pairs` and then `U` from `Pair.swap`'s result. A function or method with trait bounds is never a value (`SFR-E0010`). An expected function type of another arity is `SFR-E0008`.
2. **Lending.** Where the expected type takes a parameter by value, `X`, and the function takes it as `&X`, the value has the expected parameter type there, so `Point.norm` is a `fn(Point) -> int` inside `map(&points, Point.norm)`. A call of the value then passes the argument by value, and the function reads it through a borrow for the call, as a temporary receiver is lent (v0.17). A `&mut X` parameter against `X` is `SFR-E0008`, as the change would be lost.

A function whose result is a borrow is not a value (`SFR-E0031`). A method value is never a constant (`SFR-E0062`).

### Bound methods (v0.65)

`v.m` without a call, where `m` is a method of the type of `v` (a struct, an enum, a built-in type's trait method, a `dyn`'s trait method, or a method of a type parameter's bound) and not a field of it, is a function value that holds its receiver. The checker treats it as the closure `fn(a: A, ...) { v.m(a, ...) }`, with the method's parameters after `self` and their types (the receiver's type arguments substituted), checks that closure as any other, and records it in place of `v.m`. So `p.dist` is a `fn(&Point) -> int` for `dist(self: &Point, other: &Point) -> int`, and `p.norm` a `fn() -> int`. The closure's parameters have names no program can write, so they never meet a local.

- **Lending.** Where the expected function type takes a parameter by value and the method borrows it, the closure takes it by value and lends it to the method, as rule 2 above does: `map(&points, origin.dist)` works, and `origin.dist` is a `fn(Point) -> int` there. A method parameter whose type names one of the method's own type parameters (`o.map` for `map[U]`) takes it from the expected type, and is `SFR-E0010` where no function type is expected.
- **The receiver** is a local, or fields of one (`game.player.norm`): `v` is evaluated when the value is made, by capturing the local it starts from. Any other receiver, a call (`make().norm`), an element (`points[0].norm`), `clone(p)`, is `SFR-E0091`, whose fix binds it to a local first.
- **What is held** follows `self`, and is the move checker's business (see `memory-safety.md`): `self: &T` holds a copy of the local, which is read, not moved, and may be a borrow; `self: T` moves the local in; `self: &mut T` changes the local, so the closure is a changing closure (v0.62), confined to one call.
- **Hover** on `m` shows the bound value's type (`fn() -> int`); definition, references, and rename treat `m` as the method, and `v` as the local, as in a call.
- **Not bound:** an associated function (`p.origin`, no receiver) and a map's or set's built-in method (`m.get`) are `SFR-E0073`. A bound method is never a constant (`SFR-E0062`).

### Variants as functions (v0.65)

`E.V` for a variant with fields, where a function type or nothing in particular is expected, is the closure `fn(f1, ...) { E.V(f1: f1, ...) }`: a function of its fields in their declared order, `fn(int) -> Shape` for `Circle(r: int)`, `fn(int, int) -> Shape` for `Rect(w: int, h: int)`. A generic enum's variant takes its type arguments from the expected function type, so `map(&xs, Option.Some)` gives `[Option[int]]` and `ok: fn(int) -> Result[int, string] := Result.Ok` works; where nothing fixes them it is `SFR-E0010`. The fields are taken by value, so a function type that lends one, `fn(&C) -> Option[C]`, is `SFR-E0008`, as it is for a user enum's variant; a closure that clones the borrow builds it. Where a value of another type is expected (`s: Shape := Shape.Circle`), the fields are still needed (`SFR-E0041`). A unit variant is a value, as before. SARFAR has no bare `Some`, `Ok`, or `Err`; the variants are named through their enum.

### Closures with inferred signatures (v0.45)

A closure may leave out parameter types and its result type: `fn(x) { x * 2 }`, `fn(a: int, b) -> bool { a < b }`. A closure with every type written is checked as in v0.25, and its whole type is compared with the expected one.

**Parameter types.** A left-out parameter type comes from the expected type of the closure, which must be a function type: the parameter type at a call (of a function, a method, or a function value), the declared type of a `:=`, the type of the variable or place assigned, the return type at a `return`, a struct or variant field, an element of an array, map, or tuple whose type is expected, or the branches of an `if` / `match` whose type is expected. Each written parameter type must equal the expected one (`SFR-E0008`, at the parameter), and the closure must take as many parameters as the expected type (`SFR-E0009`). With no expected type, `f := fn(x) { x }`, `echo(fn(x) { x })`, or a closure called where it is written, a left-out parameter type is `SFR-E0069`, and so it is when the expected type is a type parameter or names one that nothing has fixed. An expected type that is not a function type at all is `SFR-E0008`. A parameter of a function type may be a whole borrow, so an inferred parameter may be one: against `fn(&[int]) -> int`, `fn(v) { len(v) }` gives `v` the type `&[int]`, with every rule of a written borrow parameter (it reads as `[int]`, it cannot be moved out of, `&mut v` needs `&mut [int]`, and a closure inside cannot capture it, `SFR-E0060`).

**The result type.** A left-out result type is the expected one when the expected type gives it in full; the body is then checked against it as against a written one, so `filter(&xs, fn(n) { n + 1 })` is `SFR-E0008` at `n + 1`. Otherwise it is inferred from the body by the rules for branches of an `if` or `match` used as a value: in the order the body is checked, the first `return` value or the body's own value sets the type, every later one is checked against it (`SFR-E0008`), and one that always leaves gives nothing. `?` inside such a closure is checked against the result type once it is known (`SFR-E0049`). A borrow is never the result: a borrowed value reads as its referent, as everywhere a value is read. When the expected result type is known only in part, as `Result[U, string]` is for `r.and_then(fn(n) { ... })` before `U` is known, a struct or variant literal that gives the value (directly, or as the value of a branch) takes the type arguments that are known from it and the rest from its fields, so `Result.Ok(value: n * 2)` is a `Result[int, string]`. A value that names nothing of the unknown part, such as `Option.None` for `Option[U]`, cannot be typed (`SFR-E0048`); write the result type, `fn(n) -> Option[int] { ... }`. The inferred result must then fit the expected type (`SFR-E0008`, at the closure).

**Order of inference at a generic call.** Type arguments are learned in this order:

1. From the expected type of the call's result, as in v0.16 (`words: [string] := map(&nums, fn(n) { to_string(n) })` fixes `U` before any argument is checked).
2. From the arguments, left to right, as in v0.16. A closure argument is checked in its turn when every left-out parameter type it needs is known by then: its written parameter and result types are learned first (`fn(a: int, b)` against `fn(T, T) -> bool` fixes `T`, which gives `b` the type `int`), then its body is checked, then its inferred result type is learned (`U` in `map`).
3. A closure whose left-out parameter type names a type parameter not fixed yet waits. Once the other arguments are checked, the waiting closures are checked, each as soon as the types it needs are known, since one closure's result can fix another's parameters, and any that still cannot be typed are checked in order and are `SFR-E0069`, unless another argument of the call already failed: then they get the poison type and no error of their own. So `apply(fn(x) { x + 1 }, 41)` for `apply[T](f: fn(T) -> T, x: T)` learns `T` from `41`.

The fields of a generic struct or variant literal are checked in the same order. The order only decides what is known when; evaluation order at run time is unchanged, so arguments still run left to right. A type argument learned from a closure may not be a borrow (`SFR-E0031`), as for any argument.

The rewritten program the later passes read carries every inferred type, so the move checker treats an inferred borrow parameter as a borrow. `TypeCheck::types_by_span` holds the closure's inferred function type at the closure and each parameter's type at its name, which is what hover shows. The formatter prints the closure as written.

### The environment (v0.67)

`env(name: string) -> Option[string]` is a built-in of the prelude's kind, like `read_file`: always in scope and typed like any function. Until v0.73 a function of your own named `env` took the name; since v0.74 that is `SFR-E0007`, as for every built-in. Its result is an ordinary `Option[string]`, so `?`, `match`, `unwrap_or`, and the combinators work on it: `port := env("PORT").unwrap_or("8080")`. A name that is not a `string` is `SFR-E0008`, and a call with another number of arguments `SFR-E0009`. The name is read, not moved, as for every built-in that only reads its arguments. Whether the call may read the variable is decided when it runs, by the grant (`SFR-E0094`), and, once a program declares capabilities, by `@allow(env...)` (`SFR-E0075`, `SFR-E0076`); this pass only types it. See `security.md`.

### Money arithmetic that says how it rounds (v0.70)

Since v0.71 decimal division says how it rounds too: `a / b` of two decimals is accepted only with a divisor whose quotients end (`SFR-E0099` otherwise), and a `*` or `/` whose exact result needs more than 18 places stops the program (`SFR-E0100`); see "Decimals" in `grammar.md`.

Money never has to be taken apart to calculate with it, every rounding and every left-over minor unit is chosen in the source text, and nothing rounds silently. `Rounding` and `Leftover` are enums of the prelude, without fields: `Rounding.HalfUp` (a tie away from zero, the commercial rule), `Rounding.HalfEven` (banker's), `Rounding.HalfDown`, `Rounding.Up`, `Rounding.Down`, `Rounding.Floor`, `Rounding.Ceiling`, with the meanings of Python's `decimal` module, and `Leftover.Spread`, `Leftover.First`, `Leftover.Last`. In the table, `r` is a `Rounding`, `m`, `a`, and `b` are `money`, and `d` is a `decimal`.

| What you want | What to write | Result |
| --- | --- | --- |
| Money times a rate or a percentage as a decimal (VAT, a discount, interest) | `mul(m, 0.19d, Rounding.HalfUp)` | `money`: the exact product, rounded once to the currency's minor unit |
| Money times a quantity | `m * 3`, `3 * m` | `money`, exact |
| Money divided by a number (a net price from a gross one, a unit price) | `div(m, 1.19d, Rounding.HalfUp)`, `div(m, 12, Rounding.HalfUp)` | `money`: the exact quotient, rounded once. A divisor of zero stops the program (`SFR-E0019`) |
| A share of an amount: days of a month, a percentage, one amount's part of another | `prorate(m, 15, 31, r)`, `prorate(m, 19, 100, r)`, `prorate(m, paid, invoiced, r)` | `money`: `m * part / whole`, exact and rounded once. `part` and `whole` are two `int`s, two `decimal`s, or two `money` values in one currency. A `whole` of zero stops the program (`SFR-E0019`) |
| How many times one amount goes into another, or a percentage of it | `ratio(a, b, 4, Rounding.HalfUp)`, `ratio(a * 100, b, 2, Rounding.HalfUp)` | `decimal`: the exact quotient, rounded once to the places named (0 to 18, v0.71). One currency (`SFR-E0070`); a `b` of zero stops the program (`SFR-E0019`) |
| Interest for a period from a yearly rate (4% a year for a month) | `prorate(balance, rate, 1200d, Rounding.HalfUp)` | `money`: `balance * rate / 1200`, exact and rounded once. Not `mul(balance, rate / 1200d, r)`: that quotient would round first, and `/` by `1200d` does not compile (`SFR-E0099`, v0.71) |
| A rate from a percentage | `pct / 100d` | `decimal`, exact: `/` keeps a divisor that is a literal whose digits have no prime factor but 2 and 5 (`100d`, `4d`, `0.5d`), v0.71 |
| A quotient of two decimals that does not end (a third, a monthly rate) | `div(a, b, 6, Rounding.HalfUp)` | `decimal`: the exact quotient rounded once to the places named, 0 to 18 (v0.71). `a / b` is `SFR-E0099` unless the divisor is such a literal |
| A decimal to a whole number | `to_int(d, Rounding.HalfUp)` | `int`, rounded as named (v0.71). `to_int(d)` drops the fraction |
| Equal parts that add up to the whole (instalments, a bill split) | `split(m, 12, Leftover.First)` | `[money]`. Each part is `m / n` rounded toward zero; the left-over minor units go one each to the first parts (`Leftover.Spread`), all to the first part (`Leftover.First`), or all to the last (`Leftover.Last`) |
| Parts in given proportions that add up to the whole (a cost key, shares) | `allocate(m, [70, 30])`, `allocate(m, [0.7d, 0.3d])`, `allocate(m, [net_a, net_b])` | `[money]`, by the largest-remainder method. Weights are `[int]`, `[decimal]`, or `[money]` in one currency |
| Another currency, the rate says how much of the **target** one unit of `m` buys (1 EUR = 1.0850 USD, and `m` is euros) | `convert(m, "USD", 1.0850d, Rounding.HalfUp)` | `money` in the target currency: `m` times the rate, exact and rounded once to the target's minor unit |
| Another currency, the rate says how much of **`m`'s currency** one unit of the target costs (1 EUR = 1.0850 USD, and `m` is dollars) | `convert_div(m, "EUR", 1.0850d, Rounding.HalfUp)` | `money` in the target currency: `m` divided by the rate, exact and rounded once. It is not `m` times a rounded `1d / rate` |
| A coarser unit: whole euros, tenths | `round_to(m, 0, Rounding.HalfUp)`, `round_to(m, 1, r)` | `money`, still written with every place of its currency (`EUR 13.00`) |
| Money from a computed decimal | `money(d, "EUR", Rounding.HalfUp)` | `money`. `money(d, "EUR")` without a rounding stays strict: a `d` finer than the minor unit stops the program (`SFR-E0071`) |
| Several products added up exactly and rounded once at the end (tax bands, a formula) | `money(amount(a) * 0.125d + amount(b) * 0.275d, currency(a), Rounding.Down)` | `money`. `+`, `-`, and `*` on decimals are exact, so the one rounding is the named one. Since v0.71 a product that would need more than 18 places (an amount times a rate of 17 or 18 places, or times a `ratio`) stops the program with `SFR-E0100` instead of rounding half away from zero on its own; `mul(a, b, 18, r)` is that product rounded once, as named. This is the case that still reads `amount`; keep `currency(a)` instead of writing the code again |
| A decimal rounded another way than half away from zero | `round_to(d, 2, Rounding.HalfEven)`, `to_fixed(d, 2, Rounding.HalfEven)` as text | `decimal`. `round_to(d, 2)` and `to_fixed(d, 2)` are unchanged: half away from zero |
| Is it negative, zero, or positive | `sign(m) < 0`, `sign(m) == 0`, `sign(d)`, `sign(n)` | `int`: `-1`, `0`, or `1` |
| Sum, difference, comparison, smallest, largest, absolute value | `a + b`, `a - b`, `-a`, `a < b`, `a == b`, `min(a, b)`, `max(a, b)`, `abs(a)` | Exact. One currency (`SFR-E0070`) |
| The number or the code, to print or store | `amount(m)`, `currency(m)` | `decimal`, `string`. Not needed for arithmetic |

Which conversion a quoted rate needs: read the quote as "1 X = rate Y". An amount in X becomes Y with `convert` (multiply), and an amount in Y becomes X with `convert_div` (divide), with the same rate both times; the ECB's reference rates are quoted as 1 EUR = rate of the other currency, so euros leave with `convert` and come back with `convert_div`. Both take a rate above zero (`SFR-E0047`) and a currency code of the table (`SFR-E0071`).

What no longer compiles, and what the diagnostic tells you to write:

| Written | Diagnostic | Its fix |
| --- | --- | --- |
| `m * 0.19d`, `0.19d * m` | `SFR-E0097` | `mul(m, 0.19d, Rounding.HalfUp)`; `Rounding.HalfEven` is what `*` did before v0.70 |
| `split(m, 3)` | `SFR-E0098` | `split(m, 3, Leftover.Spread)`, which is what it did before v0.70, or `Leftover.First` or `Leftover.Last` |
| `convert(m, "USD", rate)` | `SFR-E0098` | `convert(m, "USD", rate, Rounding.HalfUp)`; `Rounding.HalfEven` is what it did before v0.70 |
| `mul(m, d)`, `div(m, d)`, `prorate(m, part, whole)`, `convert_div(m, "EUR", rate)`, `round_to(m, 0)` | `SFR-E0098` | The same call with `Rounding.HalfUp` added |
| `m / 3`, `m / 1.19d` | `SFR-E0008` | `div(m, 3, Rounding.HalfUp)` |
| `a / b` for two amounts | `SFR-E0008` | `ratio(a, b)` |
| `m % 3`, `m * m` | `SFR-E0008` | `split`, `allocate`, `div`, `prorate`, or `ratio`, as the fix says |

Typing. `mul` and `div` take `money`, then a `decimal` or an `int`, then a `Rounding`; since v0.71 also two `decimal`s, an `int` number of places (0 to 18), and a `Rounding`. `ratio` takes two amounts, an `int` number of places, and a `Rounding` (v0.71). `to_int` and `to_fixed` of a `decimal` take an optional `Rounding` last (v0.71). `prorate` takes `money`, then two values of one of `int`, `decimal`, or `money`, then a `Rounding`. `round_to` takes a `decimal` and an `int` with or without a `Rounding`, or `money`, an `int`, and a `Rounding`. `money` takes a `decimal`, a `string`, and optionally a `Rounding`. `convert` and `convert_div` take `money`, a `string`, a `decimal`, and a `Rounding`. `split` takes a `string` and a `string`, or `money`, an `int`, and a `Leftover`. `allocate` takes `money` and an `[int]`, `[decimal]`, or `[money]`; an empty literal `[]` there is an `[int]`. A `float` is never accepted: it is not exact. An `int` beside a `decimal` as the part and whole of `prorate` is `SFR-E0008`, whose fix writes the `int` one as a `decimal` (`15d`, `to_decimal(days)`). A value of another type where the `Rounding` or `Leftover` goes is `SFR-E0008`, and a variant written without its enum, `HalfUp`, is `SFR-E0006` with `Rounding.HalfUp` as its fix. A call with another number of arguments is `SFR-E0009`; only the call that leaves out just the `Rounding` or `Leftover` is `SFR-E0098`, and the checker still types it as `money`, so the rest of the expression is checked in the same run. Since v0.71 `ratio(a, b)` and `div(a, b)` or `mul(a, b)` of two decimals, with or without one of the places and the `Rounding`, are `SFR-E0098` too, typed as `decimal`. A literal number of places outside 0 to 18 in `div`, `mul`, `ratio`, `round_to` of a `decimal`, or `to_fixed` of a `decimal` is `SFR-E0087` before the program runs.

Which currency a value has, whether a divisor is zero, and whether a result fits are known only when the program runs: `SFR-E0070`, `SFR-E0019`, and `SFR-E0020` stop it there. The exact product that `mul`, `div`, `prorate`, `convert`, and `convert_div` round must fit in about 38 digits, like the result; a larger one is `SFR-E0020`, never a wrapped amount.

`Rounding` and `Leftover` are ordinary enum types: a parameter, a field, a constant, a map value, or a `match` subject may be one, `==` compares them, and `impl Rounding { ... }` adds methods. They are reserved like `Option` (`SFR-E0007`), and unlike every other enum their values are copied, not moved, because they hold nothing: `r := Rounding.HalfUp` can be passed to any number of calls, and read out of a borrowed struct. So that a copied type is always the type its name says, a type parameter cannot be named `money`, `Rounding`, or `Leftover` (`SFR-E0007`). The built-ins read their arguments, as every built-in that does not change one. `mul`, `div`, `prorate`, `ratio`, `sign`, and `convert_div` are built-ins like `len`: a function, local, parameter, field, or method of your own may have the name, and the function is then called instead.

### Less friction (v0.72)

Typing rules of the eight changes described in `grammar.md` ("Less friction where it protects nothing").

- **Functions without a result.** A function declared without `-> type` has no result type. Its call type-checks only as an expression statement; anywhere a value is expected it is `SFR-E0101`, and so is the function named as a value, since every function type has a result. In its body `return` takes no value, and the body need not return (`SFR-E0015` does not apply). An `impl` must declare a trait's method with or without a result as the trait does (`SFR-E0056`).
- **Lent arguments.** Where a parameter has type `&T` and the argument is a place of type `T` (or of a type that converts to a `dyn` `T`), the argument is typed as the borrow `&place`. For a generic parameter `&[T]`, `T` is learned from the place's own type. The checks of a written `&place` apply: the root is a local, a parameter, or a constant, and a range's field is not a place.
- **`for` over a borrow.** When the source is a place whose root is a borrow, and its type is an array, a map, or a set, the loop is typed as the loop over `&source`: the variable has type `&T`, a map's value `&V`.
- **Built-ins as methods.** `recv.name(args)` is typed as `name(recv, args)` when `name` is a built-in whose first parameter accepts the type of `recv` and that type declares no method `name`; for `push`, `pop`, `sort`, and `reverse` as `name(&mut recv, args)`. The result type is the built-in's.
- **Borrows read by built-ins.** An argument `&place` of a built-in that only reads its arguments is typed as `place`.
- **A final `return`.** A `return` or `panic` after every path has returned is checked like any other and is not `SFR-E0017`.

Hover shows `nothing` on a call of a function without a result, and its signature without `->`. Signature help shows a built-in called as a method with its own parameters, the first of which is the value before the dot, and completion after a dot offers the built-ins that take an array, a string, a number, or `money` first, each with the call it stands for.

### The errors AI-written programs still make (v0.81)

- **A lone name in a variant with one field.** `V(n)`, where the variant `V` has exactly one field `f` and `n` is not `f`, is typed as `V(f: n)`, and `V(_)` as `V(f: _)`. The names it refuses are listed in `grammar.md`.
- **Names of a pattern with an error** have the error type, so their uses report nothing: also a name that two alternatives of an or-pattern bind at different types, or that only a later one binds. An arithmetic operator whose left operand has the error type checks the right one and reports nothing about the pair; until now it took the left one for an `int`.
- **A `&mut` borrow passed on.** An argument that is the name of a `&mut T` binding, where a built-in or the prelude's `sort_by` takes `&mut T`, is typed as `&mut name`. A name of any other type is `SFR-E0008` as before.
- **An `Option` or a `Result` read in place.** The first argument of `Option.unwrap_or`, `unwrap_or_else`, and `expect`, and of `Result`'s three and `ok`, as a method or a plain call, is typed as `clone(place)` when it is a field, an element, or the name of a borrow, and every type argument of its type is a copied type other than a function.

### Dates (v0.73)

`date` is a built-in type, written like `money`: `date(y, m, d) -> date`, `parse_date(s) -> Result[date, string]`, and the readers `year`, `month`, `day`, `weekday`, `day_of_year`, `days_in_month` (`int`), `start_of_month` and `end_of_month` (`date`), with `is_leap_year(y: int) -> bool`. `MonthEnd` (`Clamp`, `Reject`) and `DayCount` (`Actual`, `Thirty360European`, `Thirty360BondBasis`, `Thirty360US`) are enums of the prelude, reserved and copied like `Rounding`. Every convention that could go two ways is an argument:

| What you want | What to write | Result |
| --- | --- | --- |
| Days late, days of a period, days from one date to another | `days_between(due, paid)` | `int`, negative when `paid` is earlier |
| A date some days on or back | `add_days(d, 30)`, `add_days(d, -7)` | `date` |
| A due date a month or a year on | `add_months(d, 1, MonthEnd.Clamp)`, `add_years(d, 1, MonthEnd.Clamp)` | `date`; 31 January plus a month is 28 or 29 February with `Clamp`, and stops the program with `Reject` |
| Whole months of a service period | `months_between(start, end, MonthEnd.Clamp)` | `int`; the most `n` with `add_months(start, n, MonthEnd.Clamp)` not after `end` (`MonthEnd.Reject`: a month counts when `end`'s day of the month is at least `start`'s) |
| Days of an interest period under a convention | `day_count(start, end, DayCount.Thirty360US)` | `int`; 30/360 Bond Basis, 30E/360 (ISDA 2006 4.16), 30/360 US (SIA), or actual days; the divisor (360 or 365) is the caller's |
| The first or last day of the month | `start_of_month(d)`, `end_of_month(d)` | `date` |
| The earlier or the later of two | `min(a, b)`, `max(a, b)` | `date` |
| A date from input | `parse_date(s)` | `Result[date, string]`, strict `YYYY-MM-DD` |

What does not compile, and what the diagnostic tells you to write:

| Written | Diagnostic | Its fix |
| --- | --- | --- |
| `paid - due` | `SFR-E0104` | `days_between(due, paid)` |
| `due + 30`, `due - 7` | `SFR-E0104` | `add_days(due, 30)`, `add_days(due, -7)` |
| `add_months(d, 1)`, `add_years(d, 1)` | `SFR-E0098` | the call with `MonthEnd.Clamp` added, or `MonthEnd.Reject` |
| `day_count(a, b)` | `SFR-E0098` | `day_count(a, b, DayCount.Actual)`, or a 30/360 convention |
| `date(2026, 2, 30)` (literals) | `SFR-E0103` | `date(2026, 2, 28)` or `end_of_month(date(2026, 2, 1))` |
| `d == "2026-01-01"` | `SFR-E0008` | `to_string(d) == "2026-01-01"` |

Typing. The readers take a `date` or a borrow of one. `days_between`, `months_between`, and `day_count` take two `date`s; `add_days`, `add_months`, and `add_years` a `date` and an `int`. A function, struct field, local, or parameter of your own named `date`, `year`, `month`, or `day` takes the name as for every built-in. Which day a computed date is, and whether it exists, is known only when the program runs: `SFR-E0103` stops it there.

### Contracts (v0.74)

A `requires` or `ensures` clause of a function, and an `invariant` clause of a struct, is an expression of type `bool`, checked by this pass in a scope of its own. Any other type is `SFR-E0026`, with a condition on the value as its fix (`requires n + 1 > 0`, `sign(m) > 0`, `len(xs) > 0`).

| Clause | Names in scope | Their types |
| --- | --- | --- |
| `requires` | the function's parameters | as declared; a borrow reads as the value it lends |
| `ensures` | the parameters, and `result` | `result` has the return type; for `Result[T, E]` it is `T`, the value inside `Ok`; a returned borrow reads as its value |
| `invariant` | the struct's fields | as declared, type parameters of a generic struct included |

A clause never sees the body's locals (`SFR-E0006`), and `result` is a name only in `ensures`: in a `requires` it is `SFR-E0006` with the clause as an `ensures` in its fix, and a parameter named `result` in a function that has an `ensures` is `SFR-E0007`. The type parameters and bounds of a generic function are in scope, so a clause may call a method of a bound. A trait method's clauses are typed once, in the trait, with `Self` opaque: they can call the trait's methods on `self` and read the other parameters, and cannot read a field. An `impl` method's own clauses are typed with the implementing type.

A clause is not part of the body: `return` in a block inside one is `SFR-E0016`, a `?` is typed as in `main` (a failure stops the program), and an assignment through a `&mut` parameter is `SFR-E0106`. What else a clause may not do is the move checker's to say (`memory-safety.md`): it only reads.

`sum(xs)` has the element type of `xs`, which is an `[int]`, a `[decimal]`, or a `[money]`, as written or as `&xs`; any other argument is `SFR-E0008`. `sum(xs, zero)` takes a `zero` of the element type. `sum` of an `[int]` or a `[decimal]` with no elements is zero; whether a `[money]` is empty is only known when the program runs, where the one-argument form stops with `SFR-E0047`.

Whether a clause holds is not this pass's to say. It is checked on the values of each call when the program runs (`SFR-E0105`); nothing is proved before.

### The currency in the type (v0.75)

`money[EUR]` is an amount that is always in euros. The code in the brackets is one code of the currency table (`grammar.md`), not the name of a type: a struct, an enum, or a type parameter called `EUR` changes nothing, an unknown code is `SFR-E0071` with the codes one letter away in its fix (`money[EUX]`, `money[eur]`), and two codes are `SFR-E0048`. Plain `money` stays what it was: an amount whose currency is known only while the program runs. The two are different types, and so are `money[EUR]` and `money[USD]`; `[money[EUR]]`, `Map[string, money[EUR]]`, `Option[money[EUR]]`, tuples, struct fields, function types, and type arguments carry the code like any type.

**Which money type to write.** Declare `money[EUR]` wherever the currency is known when the code is written: the parameters and the result of a function that works in one currency, the fields of a record that is kept in one currency, a running total. Write plain `money` for data whose currency arrives while the program runs: what `parse_money` reads, a list of balances in several currencies, a function that works on any currency (`mul`, a formatter, a `Label` for money). The declaration is then the boundary: data is checked where it enters it, once, and everything under it is in the currency it names.

**What is known.** `money(d, "EUR")` and `money(d, "EUR", r)` with the code written as a string literal are `money[EUR]`; with a computed code (a variable, a constant, a call) they are plain `money`. `convert(m, "USD", rate, r)` and `convert_div` with a literal target are `money[USD]`. Everything that works on an amount keeps its code: `mul`, `div`, `prorate`, `round_to`, `abs`, `-m`, `m * n`, `n * m`, `split` and `allocate` (a `[money[EUR]]`), `sum`, and `min` and `max`. A local that is not `mut` takes the type of its first value, so `fee := mul(net, 0.02d, Rounding.HalfUp)` with `net: money[EUR]` is a `money[EUR]`. `currency(m)` of a `money[EUR]` is always `"EUR"`. `parse_money` returns a `Result[money, string]`: the text decides.

**Two amounts in one operation.** `+`, `-`, the comparisons, `==`, `!=`, `min`, `max`, `contains`, `assert_eq`, the two amounts of `ratio`, the `part` and `whole` of `prorate`, and `sum(xs, zero)` need one currency.

| The two types | Before the run | While it runs |
| --- | --- | --- |
| `money[EUR]` and `money[EUR]` | accepted; the result is `money[EUR]` | nothing can differ |
| `money[EUR]` and `money[USD]` | `SFR-E0107`, with the conversion as its fix | does not run |
| `money[EUR]` and `money` | accepted; the result is `money[EUR]` | the plain side is checked, `SFR-E0070` |
| `money` and `money` | accepted; the result is `money` | checked, `SFR-E0070`, as before v0.75 |

The result of a mixed pair can be called `money[EUR]` because the operation itself refuses any other currency. `sum(xs, zero)` of a `[money[EUR]]` and a plain `zero` checks the `zero` (`SFR-E0108`), since with no elements it is the result.

**A value that goes to a place.** A place is a parameter, a result, a field of a struct literal, a local with a written type, a variable or a field or an element that is assigned, the element type of an array that is pushed to, the value type of a map that is inserted into.

| The value | The place | |
| --- | --- | --- |
| `money[EUR]` | `money` | goes freely: the place promises less than the value keeps |
| `money` | `money[EUR]` | checked at that point while the program runs; another currency stops it with `SFR-E0108`, which names the place |
| `money[USD]` | `money[EUR]` | `SFR-E0107` before the run |

The same holds part by part for a value that holds amounts: a `[money]` passed where a `[money[EUR]]` is wanted is checked element by element at that point (one look at each amount, so a list of a million amounts costs a million comparisons of a code, once), a `Map[string, money]` value by value, an `Option`, a `Result`, a tuple, and a struct or an enum through the fields its declaration gives it, a type that holds itself included; a `[money[EUR]]` goes where a `[money]` is wanted freely. A shared loan follows what it lends: `&xs` of a `[money]` is checked where a `&[money[EUR]]` is wanted, and a place lent without a written `&` (v0.72) too. The diagnostic says which part was wrong, from the amount outwards: ``and field `net` of element 2 of `lines` is in `USD` ``. For a part there is no call to write in its place (a part cannot always be written, and converting one element does not make a `[money]` a `[money[EUR]]`), so the fix says that every amount must be converted where it is read or made, before it gets here, or the place declared `[money]`.

A local declared without a type takes the type of its first value, the code included, unless it is `mut`. A `mut` local is assigned again later, and what it is first given, often a zero in some currency, says nothing about what it will hold: `mut last := money(0d, "EUR")` is a plain `money`, as is `mut xs := [money(0d, "EUR")]` a `[money]`, so a program that later assigns it an amount in another currency runs as it did before v0.75, and it can be lent as `&mut [money]`. (One model-written program of the benchmark that passed every test did exactly that, with a zero in euros as the placeholder for an amount in dollars.) A local that is meant to stay in one currency says so: `mut total: money[EUR] := money(0d, "EUR")` is a place in euros, and `total = amount_from_data` is then checked like any other. Either way nothing wrong gets further than the next declared place: a plain `total` returned from a function that returns `money[EUR]` is checked there.

**What joins.** The elements of an array literal, the values of a map literal, and the branches of an `if` or a `match` used as a value, where no type is asked of them, have one type: where they differ in a currency, that part is plain `money`. `[money(1d, "EUR"), money(1d, "USD")]` is a `[money]`, a list of amounts in several currencies, and `if c { eur } else { usd }` is a `money`. Where a type is asked (`xs: [money[EUR]] := [...]`, an argument), each element and each branch goes to that type by the rules above.

**Two kinds of type keep the currency exactly.**

- A `&mut` loan. `&mut xs` of a `[money[EUR]]` is not a `&mut [money]`, and the other way round: what the callee writes through the loan, the owner reads again, so a callee that may write any currency cannot be lent an array of euros, and one that writes only euros cannot be lent an array whose owner then reads it as plain money without the owner knowing more. Both are `SFR-E0008`, whose fix names the two declarations that agree: the local with the type the loan wants (`mut xs: [money] := ...`), or the parameter with the local's (`&mut [money[EUR]]`). `push`, `insert`, and an assignment through the loan check the value they are given, as any place does.
- A function type. A function value is called, not looked into, so it goes only where every argument it will be given and every result it will give goes freely: a `fn(money) -> money[EUR]` goes where a `fn(money[EUR]) -> money` is wanted (it takes more and promises more), and so a closure written for any money, `fn(a: money, b: money) -> bool { a < b }`, works on a `[money[EUR]]` as it did before. A `fn(money[EUR]) -> money[EUR]` is not a `fn(money) -> money`, and a `fn(money) -> money` is not a `fn(money) -> money[EUR]`: both would need a check inside the function. That is `SFR-E0008`, whose fix is the closure of the wanted type that calls the function, in whose body the argument and the result are checked as they pass.

**Generic code.** A type parameter stands for the type with its code: `first(&prices)` of a `[money[EUR]]` is a `money[EUR]`. A currency that a type parameter took from one argument is not a place the next argument must fit: where two arguments of one parameter differ in a currency, the parameter is plain `money`, as the elements of an array literal are, provided every earlier argument still goes to the plain type freely. So `pick(eur, amount_from_data)` is a `money` and nothing is checked that was not checked before v0.75, and a function value that fits only the plain type does the same: `fold(&prices, money(0d, "EUR"), fn(acc: money, m: money) -> money { acc + m })` has `A` as plain `money`. Where an earlier argument fixed the parameter, because a `&mut [T]` or a function value does not go to the plain type, a later argument is a value that goes to a place: checked at that point (`SFR-E0108`), or refused (`SFR-E0107`). A type parameter that the expected type of the result fixes is a declaration: in `kept: money[EUR] := pick(a, b)` and `o: Option[money[EUR]] := Option.Some(value: x)`, each argument goes to `money[EUR]` by the rules of a place. Only a type that names a currency fixes a parameter this way: where plain `money` is asked (`any: money := apply2(wrap_e, v)`, the second argument of `min`), the parameter still takes the `money[EUR]` that a function value such as `wrap_e: fn(money[EUR]) -> money[EUR]` needs, and the result goes to the plain place freely. And the type the elements before it give a call inside an array or map literal, or a branch of an `if`, is not a declaration at all: `[e, id(u)]` is a `[money]`, as `[e, u]` is. A fixed parameter gives way only to a function value, which cannot be checked where it is passed: `fees: [money[EUR]] := map(&lines, fn(l: Line) -> money { l.fee })` has `U` as plain `money`, and the `[money]` that `map` returns is checked where it enters `fees`. A closure with a type left out takes it from what is known where it stands, as it always has: in `fold(&prices, money(0d, "EUR"), fn(acc, m) { acc + m })`, `acc` is a `money[EUR]` and so is the result, which is the precise type when the body keeps the currency, and a place its value is checked against when it does not; write the closure's types, `fn(acc: money, m: money) -> money`, for a fold over amounts in any currency. Closures in one array literal are joined by what each returns. A type parameter with a trait bound never stands for a type with a code: for `double[T: Twice](x: T) -> T` and a `money[EUR]` argument, `T` is `money`. An `impl Twice for money` is written for every currency and may return any, so the result is plain `money`, checked where it enters a place with a currency. A trait is implemented for `money`, not for `money[EUR]`, and the method of such an `impl` takes and returns what the trait declares (`SFR-E0056` otherwise).

**A type that holds itself.** A struct or an enum is compared field by field through its declaration, and a type that holds itself (`struct Node[T] { v: T, kids: [Node[T]] }`) is met again inside itself. For data the checker goes on as if the inner one added nothing, since the comparison of the outer one finds whatever differs, and the run-time check follows the value into every part however deep. Inside a function type, or a `&mut`, nothing is checked while the program runs, so there nothing is taken on trust: a function that returns the very type being compared, `struct G[T] { v: T, f: fn(int) -> G[T] }`, makes a `G[money]` not a `G[money[EUR]]` (`SFR-E0008`), exactly as `f: fn(int) -> T` does, and so does a type compared earlier as data and met again as a function's result, a type reached through another type that holds the first, and a callback (`fn(fn(G[T]) -> int) -> int`). The free direction is not affected: a `G[money[EUR]]` whose function returns a tree of euros still goes where a `G[money]` is wanted.

**What is guaranteed.** No value whose currency is not `X` is ever in a place of type `money[X]`. Three things enforce it, each on its own:

1. The static rule. Two types that differ in a currency are different types, and a value goes from one to the other only by the flows above: freely where the place promises less, never where the types name two currencies, and never through a `&mut` loan or a function type unless every amount that will pass goes freely.
2. The run-time check at each flow. Where plain `money` enters a place with a currency, the interpreter looks at every amount of the value right after the expression that made it (`SFR-E0108`), and it does not start a program in which such a check is in no compiled code.
3. A second look in the operators and built-ins. Every operand of `+`, `-`, `*`, unary `-`, and the comparisons, and every argument of a built-in (`mul`, `div`, `prorate`, `convert`, `convert_div`, `round_to`, `ratio`, `min`, `max`, `abs`, `sign`, `amount`, `currency`, `split`, `allocate`, `sum`, `sort`, `contains`, `assert_eq`, `to_string`, ...), that the type checker typed `money[X]` is compared with `X` once more when it is used, and so is every element of a `[money[X]]` given to an operation that reads them all (`sum`, `sort`, `contains`, `allocate`, `==`, `assert_eq`). A difference is a mistake of the type checker, not of the program: it stops the program with the internal error `SFR-E0025` before anything is computed from the amount. It costs one comparison of two codes for each such operand, and nothing for plain `money`: a loop of 2 million additions of `money[EUR]` amounts, which does nothing else, took about 5% longer with it (1.05 s against 0.99 s, the best of nine runs each, on the machine that built v0.75).

What is not guaranteed: the checker knows a currency only from a literal code or a declaration, so `money(d, code)` with a constant `code` is plain `money`; and a check happens where a value enters a declared place, so code that never declares one (plain `money` throughout) is checked as before v0.75, where two amounts meet.

Contracts need nothing new: a clause is an expression like any other, so `requires total >= money(0d, "USD")` beside a `total: money[EUR]` is `SFR-E0107`, and a broken clause prints its values as before. See `examples/currency_types.sfr`, `examples/errors/two-currencies.sfr`, and `examples/errors/wrong-currency.sfr`.

### Secret values (v0.76)

`secret[T]` is a type of its own, with `T` any type but a borrow or a secret: a `secret[string]` is not a `string`, and a value goes from one to the other only through `secret(v)` and `reveal(s)`. Two secret types are equal when their `T`s are, exactly: no currency widens inside one (`secret[money]` and `secret[money[EUR]]` are two types; `secret(m)` where a `secret[money[EUR]]` is wanted checks a plain `m` as any place in euros does). A secret is copied when `T` is. It goes into type arguments, arrays, map values, `Option`, tuples, fields, and function types like any type, and a type parameter may stand for it.

A type *holds* a secret when it is one or contains one: through an array, a map's key or value, a set, a tuple, a type argument, and the field and variant types of a struct or enum declaration, at any depth (a function type does not: a function value holds none). The checker refuses every place where a value of such a type would be shown or read (`SFR-E0117`): `echo`, `print`, `to_string`, interpolation, `+`, `-`, `*`, `/`, `%`, unary `-`, `!`, `&&`, `||`, `<`, `<=`, `>`, `>=`, every built-in whose argument it would read (all but `len`, `push`, `pop`, `slice`, `reverse`, and `contains` of an array, the map methods with secret values, `assert_eq`, `mask`, `redact`, and `reveal`), a field or an index of a secret, a condition, a loop, a pattern that looks inside, a map key or set value, and a secret where its plain type is wanted. `==` and `!=` between two values of the same type that holds a secret are accepted, and give a plain `bool`; between a secret and a plain value they are `SFR-E0117`, with the plain side wrapped in the fix. A plain value where a secret is wanted is `SFR-E0008`, with `secret(v)` in the fix. `mask(s, keep)` takes a `secret[string]` or `secret[int]`. The whole table, the run-time net under type parameters and `dyn`, and what is and is not claimed are in `secrets.md`.

### Typed JSON (v0.77)

`from_json(text)` has the type `Result[T, string]`, where `T` is the type its result is expected to have: the declared type of a local, a parameter, a result, or a field, as for `Option.None`. `x: T := from_json(text)?` gives the call `Result[T, string]` through the `?`; no other call takes its type from what `?` gives. `T.from_json(text)` for a struct or an enum `T` names the type itself, and for a generic `T` takes the type arguments from the expected type. With no type, or with one that still mentions a type parameter a generic call has not fixed, the call is `SFR-E0048`; so is a bare call whose type would itself be a `Result` (`return from_json(t)?`), which would read a `Result` out of the document. `to_json(v)` and `to_json_numbers(v)` are a `string` for a `v` of any type that is data, and read `v` like `to_string`.

The type a call reads or writes is walked once, through the declarations of its structs and enums (`crates/sarfarc/src/types/json.rs`), into the table the interpreter decodes and encodes by. That walk is the one place that decides what JSON may carry, and what it refuses is `SFR-E0114`: a function type, a `dyn` type, a type parameter (also `Self` in a trait, and inside every generic function, whose body is checked once for all types), a `range`, a borrow, a `Map` whose key is not `string` or `date`, and an `Option` whose argument is an `Option`. A `secret[T]` (v0.76) in the type a call reads is read as a `T` and wrapped; in the type a call writes it is `SFR-E0117`, checked before the walk. A `money[EUR]` in the type is an amount that the document must give in euros; plain `money` takes any currency, and is checked as before where it later enters a `money[EUR]` place (`SFR-E0108`). See `json.md`.

### Databases (v0.86)

`db_query`, `db_query_one`, and `db_query_optional` take the type of a row from the place their result goes, by the rule of `from_json(text)` (`SFR-E0048` where nothing names it): `[T]`, `T`, and `Option[T]` in a `Result[..., string]`. `T` is an `int`, `decimal`, `string`, `date`, `bool`, or `float`, or a struct of such fields and of `money`, each plain, in an `Option`, or in a `secret`; anything else is `SFR-E0125`, and so is a value after the SQL that has no counterpart in the database. The database's name and the SQL are string literals (`SFR-E0124`): the checker reads the SQL far enough to know its first word, that there is one statement, and its parameters, which it compares with the values. None of the five is a function value (`SFR-E0010`). See `databases.md`.

## What this pass does not do

Moves are a separate pass, after this one, described in `docs/memory-safety.md`. This pass does not accept or reject a use after move. No borrowing and no regions. There is no overloading of user functions; built-ins have a few fixed forms each (`div` of money or of two decimals, `round_to` with or without a `Rounding`), chosen by the types of their arguments. Closures arrived in v0.25, with written parameter and return types, which may be left out since v0.45 where the expected type or the body gives them. This is still not a general inference engine: types flow from what is expected and from what is checked first, never backwards from a later use. Generics arrived in v0.16, and bounds on type parameters in v0.23: a type parameter supports what every type supports, plus the methods of its bounds. Type arguments are inferred by unification at calls, struct and variant literals, and from the expected type (`SFR-E0048` when they cannot be).

## Type names (v0.12)

Every type written in source, in a parameter, a return type, a local's annotation, or a struct or variant field, is resolved against the declared structs and enums. An unknown name is `SFR-E0039`, reported once, and the type becomes `Error` so it does not cascade. A type of a file imported with an alias (v0.53) is written through the alias, `c: shapes.Circle`, `[shapes.Shape]`, `Map[string, shapes.Circle]`; it is the same type wherever it is written, so a value built in one file is accepted by a function of another. Through an alias, a name the file does not declare is `SFR-E0006`, and one it does not make `pub` is `SFR-E0077`; such a type becomes `Error` as well. Messages name it with its alias, `shapes.Circle`. Since names are resolved when the files are loaded (see `docs/grammar.md`), checking needs no rule for aliases: an aliased item is an ordinary item with a longer name. A struct field may name a struct declared later in the file. A borrow type inside a struct field is `SFR-E0031`: references cannot be stored in data structures. Those are later phases in `docs/roadmap.md`.
