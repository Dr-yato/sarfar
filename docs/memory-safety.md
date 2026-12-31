# Memory safety (v0.19)

Roadmap phase 7 is ownership, borrowing, and regions. v0.3 delivered moves and an explicit `clone`. v0.4 added **second-class borrows**: `&x` and `&mut x`, which a function can take as a parameter and a `for` loop can iterate. v0.5 extends them to **elements** (`&xs[i]`, `&mut grid[r][c]`) and to **`for v in &mut xs`**, which writes each element in place. v0.6 lets a function **return** `&T` or `&mut T` that points into one of its borrowed parameters. v0.7 lets a **local** hold a borrow until the end of its block. There is still no garbage collector, no lifetime annotation, and no `unsafe`.

The pass is `crates/sarfarc/src/ownership/` (`mod.rs`, with loan conflicts in `loans.rs` and last-use analysis in `last_use.rs`). `sarfar check` and `sarfar run` run it after a clean typecheck and before the interpreter. A move or borrow error is a static diagnostic: the program does not start, and `run` leaves stdout empty. Human text and `--output json` are two views of the same diagnostic.

## What is copied and what is moved

| Type | Semantics |
| --- | --- |
| `int`, `bool`, `float` (v0.26), `decimal` (v0.30), `money` (v0.46), `string` (v0.68), `range` (v0.58), `date` (v0.73) | Copy. Passing, assigning, or reading one leaves the original usable. A range's fields cannot be assigned or lent (`SFR-E0012`, `SFR-E0032`): a range does not change in place, so a new one is assigned to a `mut` binding instead, and `for i in &mut r` is `SFR-E0011`. |
| `string` (v0.68; moved from v0.3 to v0.67) | Copy, like `int`: passing, assigning, returning, capturing, or binding one in a pattern leaves the original usable, and one can be read out of a stored or borrowed array, map, struct, tuple, `Option`, or enum payload (`s := xs[i]`, `d := inv.due_date`, `for name in &names { f(name) }`). Each copy is a separate value: changing one `mut` string never changes another. See "Strings are values (v0.68)" below for what a copy costs. |
| `[T]`, including `[int]`, `[string]`, and `[[int]]` | Move. The array value moves as a whole. An element of a copied type (`int`, `bool`, `string`, ...) read with `a[i]` is still a copy, and the array stays. |
| An enum value (v0.13) | Move, like a struct, even for a variant without fields. The exceptions are the prelude's `Rounding` and `Leftover` (v0.70), and `MonthEnd` and `DayCount` (v0.73), which are copied, like a `bool`: they have no fields and no type parameter, and a program cannot declare a type with either name, so `r := Rounding.HalfUp` can be passed to any number of calls and read out of a borrowed struct. An enum named `Rounding` in a file imported with an alias is another type, `alias.Rounding`, and moves. A type parameter cannot be named `money`, `Rounding`, or `Leftover` (`SFR-E0007`), so a name that means a copied type never stands for a type that moves. |
| A trait object, `dyn Trait` (v0.56) | Move, whatever the value behind it: a `dyn Label` holding an `int` moves too. |
| `secret[T]` (v0.76) | As `T`: `secret[string]` and `secret[int]` are copied, `secret[[int]]` and `secret[Customer]` are moved. `secret(v)` and `reveal(s)` take their argument as a call of a function does, so `secret(xs)` moves `xs` and `reveal(s)` moves a secret that is not copied. |
| A struct (v0.12) | Move, even when every field is `int`. A field read with `p.f` follows the same rules as an element read: a read copies, a field of a copied type (a `string` since v0.68) is copied out, and moving an array, map, struct, or other non-copy field out of a stored value is `SFR-E0029`. |

There is no garbage collector. A value is dropped when its binding ends, when it is moved into a new owner and the previous owner is overwritten, or when an expression statement discards it. The interpreter stores a moved slot as empty. A later use of that slot is a bug in the checker (`SFR-E0025`), not a second user-facing error: the checker is supposed to reject it first.

## Where a move happens

These contexts move an array, a map, a set, a tuple, a struct, an enum value, or a `dyn` value. `int`, `bool`, `string` (v0.68), and the other copied types are copied in the same positions.

- The initializer of `:=`
- The right-hand side of `=`
- A function argument, left to right
- `return`
- An element of an array literal, left to right
- The array in `for x in array`
- An expression statement, which moves the value and drops it

`=` on a `mut` binding evaluates the right-hand side first, then writes the binding. That reinitializes it, so `s = s` and `s = take(s)` are legal: the move feeds the assignment.

## Reads that do not move

`echo`, string interpolation, comparisons, arithmetic, unary operators, `if` conditions, and `repeat` counts read a value. A read of an array or a struct deep-copies it for that use and leaves the binding in place. A read is not a borrow and cannot be stored.

`clone(expr)` is the explicit deep copy. `clone` is a keyword, not a method, because SARFAR has no methods yet. `clone(s)` has the same type as `s`. The operand is read, not moved.

```sfr
title := "SARFAR"
echo(title)            (* read; title is still usable *)
owned := clone(title)  (* second owner *)
```

## Strings are values (v0.68)

Until v0.67 a `string` moved like an array, which stopped many correct programs and protected nothing: a string cannot be changed in place, so a second owner can never see a change made through the first. In the accounting benchmark, a third of the first attempts that did not compile failed only on string moves (`SFR-E0028`, `SFR-E0029`, `SFR-E0034`), mostly in date parsing. Since v0.68 `string` is a copied type (`Type::is_copy`), so the checker treats it exactly as it treats an `int` in every rule of this document: calls, `:=`, `=`, `return`, closure captures, pattern bindings, loops (no `SFR-E0030`), guards, loop borrows, borrow locals, returned borrows, and generic code called with a `string`, where a `T` is still moved. Containers of strings are not copied: `[string]`, `Map[string, V]`, `Set[string]`, `(string, int)`, `Option[string]`, structs, and enums move as a whole, as before. `clone(s)` still works and is the same as `s`.

**What a copy costs.** The interpreter stores a string as its own buffer of bytes (`Value::Str(String)`); strings share nothing. Every use of a string copies all of its bytes: a read did already (an `echo` or a comparison copies the value for that use), and since v0.68 so does every use that moved it before (an argument, a `:=`, a `return`, a capture, an element read out of an array). So passing a string of n bytes costs O(n) time and memory, where a move cost nothing. Under a step limit a copy counts as one step for every 1,024 bytes (v0.40), the same charge as any other copy. For the short strings of accounting code (codes, dates, names) this is negligible; a program that passes a megabyte of text around in a loop pays for each copy, and can pass `&text` instead to lend it without a copy.

## Indexing

Indexing a temporary may move an element out, because the temporary ends:

```sfr
echo([[1, 2]][0][1])
echo(["a"][0])
```

Indexing a stored array may copy an element of a copied type: an `int`, a `bool`, or, since v0.68, a `string`, so `first := words[0]` and `f(words[0])` leave `words` whole. Since v0.4, *reading* any element is also fine, because a read copies: `echo(rows[0])`, `"{rows[0]}"`, and `rows[0] == ["a"]` leave `rows` whole.

Moving a `[T]`, struct, or other non-copy element out of a stored array is still `SFR-E0029`: binding it with `:=`, passing it by value, or returning it. Copy that element with `clone`:

```sfr
rows := [["a"], ["b"]]
echo(rows[0])           (* read: fine *)
first := clone(rows[0]) (* owned copy *)
word := rows[0][0]      (* a string: copied, v0.68 *)
```

Partial moves (a hole left inside an array) are not implemented. The whole array moves, or an element is copied with `clone`.

Struct fields (v0.12) work the same way. `echo(u.tags)` and `u.age + 1` read. `n := u.name` copies the `string` field (v0.68; `SFR-E0029` before), and `t := u.tags` for a `[string]` field is `SFR-E0029`; write `t := clone(u.tags)`. A field of a temporary may be moved out: `make().name`. A struct literal moves each field value into the new struct, left to right in the order written.

## Method receivers (v0.14)

A method call is checked and run as the plain call it stands for: `p.shift(1)` is `Point.shift(&mut p, 1)`, so the receiver follows the rules for a call argument. `self: &T` lends the receiver, `self: &mut T` lends it exclusively (no other argument may mention it), and `self: T` moves it. Arguments run left to right after the receiver is lent. A method may return a borrow of `self`, which is a borrowed parameter, and the caller may keep it in a borrow local. Since v0.72 an argument may read the receiver a method takes as `&mut`: `xs.add(xs.total())`, which is `T.add(&mut xs, T.total(&xs))`, is accepted, because `total` has returned an owned value before `add` runs (see "Arguments are evaluated first (v0.72)"); `xs.merge(&xs)` is still a conflict.

## Maps (v0.19)

A map is moved like an array. Its methods are calls with the map lent first: `m.insert(k, v)` lends `m` as `&mut`, and `m.get(k)` lends it as `&` and returns a copy. Since v0.72 `m.insert(m.len(), v)` and `m.insert(k, m.get(k).unwrap_or(zero) + v)` are accepted: the arguments are owned values before `insert` runs (`SFR-E0035` until v0.71). No method hands out a borrow into a map, so a map can be changed while values read from it are still in use. Only a loop lends its values: `for key, value in &m` (v0.33) and `for key, value in &mut m` (v0.51, rule 17), and only while the loop freezes the map.

## `?` and temporaries (v0.17)

`x?` takes `x` the way the surrounding expression does: in `n := parse_int(s)?` the result is moved, and `echo(o?)` reads `o`. On failure `?` returns from the function. That is a `return` in the middle of an expression, so the interpreter cuts its operand stack back to the frame's base on every return.

A `self: &T` method may borrow a temporary for one call (`parse_int(s).is_ok()`). That is sound because the temporary outlives the call, the method cannot move out of `self` (`SFR-E0034`), and it cannot write through it. A method that returns a borrow could hand back a pointer into the temporary after it is gone, so it still needs a named receiver, as does any `&mut self` method.

## Generics (v0.16)

Inside a generic item a value of type `T` is treated as non-copy: it moves, and a use after the move is `SFR-E0028`, whatever type the caller supplies. A type argument is never a borrow (`SFR-E0031`), so generic code that stores a `T` in an array or a struct cannot store a loan. The interpreter runs generic code once for every instantiation; generics change nothing at run time.

## Control flow

`match` (v0.13) reads its subject, as `if` reads its condition: the subject is copied for the match and stays usable. A tuple written as the subject, `match (a, b)` (v0.37), reads each of its parts the same way, so `a` and `b` stay usable, and either may be a loop borrow. The arm bindings are owned copies of the fields, so they may be moved. Each arm starts from the state before the `match`. Afterwards a binding is live only if it is live at the end of every arm, the same rule as `if` / `else`.

After `if` / `else`, a binding is still live only when it is live on both paths. A move on one side only makes the name moved after the `if`, including when there is no `else`. That rejects some programs a run would have survived. It does not accept a use that might be a use after move.

Inside `repeat`, `for`, or `while` (including the `while` condition, which runs every iteration), moving an array, struct, or other non-copy value that was declared outside that loop is `SFR-E0030`; a `string` is copied, so passing one on inside a loop is fine (v0.68). The next iteration would see a moved value. A binding declared inside the loop, and the `for` variable, may be moved: each iteration starts fresh. Updating a copied `int` with `n = n + 1` is unchanged.

### A return ends its path (v0.69)

The checker follows each path through a function body to where it ends. A path ends at `return`, at a statement call of the built-in `panic` (also as the last expression of a branch used as a value), at `break`, and at `continue`. A path that has ended adds nothing to the state where branches meet:

- A branch of an `if`, `else if`, or `else`, an arm of a `match`, statement or value form, or a nested `{ ... }` block that ends in `return` or `panic` on every path through it does not count after the construct. So `if flag { return out }` followed by `return out` is accepted: the move in the branch happens only on a path that has left the function. A branch that moves and goes on still counts, and so does one where only an inner `if` returns.
- Inside a loop, a move of a value declared outside it is `SFR-E0030` only when a path from the move reaches the loop's next iteration: the end of the body, or `continue`. When every path from the move ends in `return` or `panic` first (`return out`, `return total(out)`, `n := total(out)` then `return n`), it is not. A `while` condition runs again on every iteration whatever the body does, so a move there is always `SFR-E0030`.
- `break` after a move leaves the loop with the value moved: the move does not reach this loop's next iteration, and after the loop the value is moved (or maybe moved, which is the same to the checker), so a later use is `SFR-E0028`. Leaving an inner loop does not leave the outer one: a value declared outside both is still `SFR-E0030` there, while one declared in the outer loop's body is moved once per outer iteration, which is fine.
- `?` returns early only when it meets an error; a value it consumes is moved on the path that goes on, as before.
- A `return` inside a closure ends the closure's paths, not those of the code around the closure.
- The right side of `&&` and `||` may be skipped, so a path that ends inside it, as in `ok := a || (if c { return 1 } else { panic("no") })`, does not end the code after it: the state after the operator joins the state after the left side with the state after both, and moves before it still count. This holds in a `while` condition and a `match` guard too.

After a loop, a binding is live only if it is live before the loop (a loop may run zero times) and on every path that leaves it: `break`, and `continue` or the end of the body followed by the loop's end. Before v0.69 the state after a loop was the state at the end of its body, so `y := x` then `for i in 0..n { x = [3] }` then `echo(x)` was accepted and, with `n` 0, stopped the interpreter with `SFR-E0025`; it is now `SFR-E0028`. A `while true` loop is treated the same way, so a value moved before it and assigned in it is still moved after it.

The type checker already refuses a statement after `return`, `panic`, `break`, or `continue` in the same block (`SFR-E0017`), and an `if` or `match` whose every branch returns ends its block the same way, so the move checker never has to check code after a path ends, with two exceptions. One is an `if` whose branches all `break` or `continue`: the statements after it never run; the checker reports no `SFR-E0030` there, and any use-after-move it reports there is in code that cannot run. The other, since v0.72, is a `return ...` or a `panic(...)` written after every path has already returned, which the type checker accepts (a final `return 0` after an `if` / `else` that returns in both branches): the move checker skips such a statement when the path it is on has ended, so `return out` after two branches that each returned `out` is not a use of a moved value. It never runs, so there is nothing to protect.

`SFR-E0030` is decided when the path is known, but it is reported in its place among the other diagnostics, in source order, and once per move, however many paths from it go round.

`for x in nums` moves `nums` once, before the body. The loop variable owns each element for that iteration. To keep `nums`, loop over a borrow instead (see below):

```sfr
for x in &nums {
    echo(x)
}
echo(nums)   (* still here *)
```

`&&` and `||` still short-circuit at run time. The move checker looks at both sides anyway. `false && take(s)` is treated as a move of `s` even though the call does not run. That can reject a program; it cannot hide a use after move.

### `if` and `match` as values (v0.22)

An `if` or `match` used as a value is checked exactly like the statement form, with one addition: the last expression of each branch is a use of its place, as the surrounding expression would use it. In `x := if c { s } else { t }` both `s` and `t` are moved, so afterwards both are gone (the checker cannot know which branch ran, so it takes the union, the same rule as for `if` statements). In `echo(if c { s } else { t })` the value is only read, so `s` and `t` stay. A branch is its own block: its bindings, and any borrow local it declares, end where the branch ends, and moving a value declared outside a loop from inside the loop is still `SFR-E0030`. Inside a call, an `if` argument that reads or moves a name used by another argument is checked against that argument like any other mention (`SFR-E0035`). A returned borrow cannot be moved out through a branch (`SFR-E0034`).

### Traits (v0.23)

Traits add no rule. A method called through a bound is the plain call `Trait.method(receiver, args)`, where the receiver is lent as the trait's `self` type says, so every move and borrow rule applies to it as it does to any call: a `self: &mut Self` method needs a `&mut T` (`SFR-E0033` for a `&T` or an immutable binding), a `self: Self` method moves the value, and `x.absorb(&x)` is `SFR-E0035` (`x.bump(x.value())`, which only reads `x` for an argument, is accepted since v0.72). The move checker reads the generic function once, as written, with each trait method as a function that has a signature and no body; an error inside it is reported once, however many types the function is used with, and also when it is never used. References stay second-class: a type argument is never a borrow (`SFR-E0031`), a trait signature may use `&Self` and `&mut Self` only as a whole parameter or result type, and a returned borrow must be rooted in a parameter of the impl method (`SFR-E0036`) and is frozen like any other returned borrow.

### Trait objects (v0.56)

A `dyn Trait` owns the value behind it and moves like any value that is not copied, so `t := s` empties `s` (`SFR-E0028` on a later use), an element cannot be moved out of a `[dyn Shape]` (`SFR-E0029`), and a method that takes `self: Self` consumes it. A value converted to a `dyn` follows its own type where it is written: `s: dyn Shape := c` moves the `Circle` `c`, and `s: dyn Label := n` copies the `int` `n`, leaving `n` usable; the `dyn` local is then moved, never copied. `&dyn Shape` and `&mut dyn Shape` are borrows with the existing rules: a loop over `&mut shapes` lends each element as `&mut dyn Shape`, and a `self: &mut Self` method changes the value behind it in place. `&c` for a `Circle` `c` lends `c` as a `&dyn Shape` where one is expected; the loan is the same as any `&c`, so `c` cannot be changed while a borrow local holds it. `&mut c` does not convert to `&mut dyn Shape`, since the callee could store a value of another type into `c`'s slot. References stay second-class: a `dyn` holds its value, never a borrow (`dyn` of a `&T` cannot be written), and `[&dyn Shape]` is `SFR-E0031` like any stored reference. At run time a `dyn` is the value itself, with no box or wrapper, so dropping it drops the value, and the interpreter's move checks are unchanged.

### Namespaced imports (v0.53)

These add no rule. An alias only changes which item a name stands for, and that is settled when the files are loaded, before this pass runs: `shapes.area(&c)` is a plain call that lends `c`, `shapes.Circle(r: 2.0)` builds a struct that moves like any other, and a method of an imported type takes its receiver as its `self` type says. A value of a type from another file moves, copies, and is borrowed exactly as it would in one file, and `pub` decides only who may name an item, never who may own or borrow a value.

Import lists and re-exports (v0.60) add none either: `area(&c)` after `import "geo/shapes.sfr" (area)` is the same call as `shapes.area(&c)`, settled at load, and a moved value of a type imported by name is moved (`SFR-E0028`), as the test `ownership_is_unchanged_for_imported_types` checks.

### Dependencies (v0.59)

These add no rule either. A file of a dependency, `import "geo:shapes.sfr" as shapes`, is loaded like any imported file, so a `shapes.Circle` from another package moves, is cloned, and is borrowed as one from the same directory would be (`types_and_ownership_of_a_dependencys_items_are_checked_as_any_others` in `crates/sarfarc/tests/packages.rs`).

### Guards (v0.27)

A `match` guard runs before its arm is chosen, and a failed guard moves on to the next arm, so a move inside a guard would happen even when its arm is not taken. Guards therefore only read: moving a value in one is `SFR-E0034`. A name arm on an `int`, `string`, or `bool` binds an owned copy of the value, which the arm's body may use freely: all three are copied.

### Or-patterns and `@` bindings (v0.42)

These add no rule. A `match` still reads its subject, and every name a pattern binds is an owned copy: a field, a name arm's value, and a `name @` binding's whole value alike. So `whole @ Some(value: s)` gives two separate values, not a value and a loan into it, and the arm's body may move `whole` and `s` once each while the subject stays usable after the `match`; there is nothing to move twice. Moving one of them twice is still `SFR-E0028`, and moving one in a guard is still `SFR-E0034`. The alternatives of an or-pattern bind the same names at the same types (`SFR-E0065`), and the body is checked once for all of them, so a name moved in the body is moved whichever alternative matched. Inside a tuple pattern (v0.37) nothing changes either: `match (name, tag)` reads `name` and `tag`, which stay usable and may be loop borrows, and `(who @ "ada" | "bob", _)` binds an owned copy. The patterns of `for (a, b) in ...` and `(a, b) := ...`, and the struct patterns of `for` and `:=` (v0.66), whose names own their parts rather than copies, take no `name @` binding or or-pattern (`SFR-E0043`).

### Struct patterns (v0.66)

These add no rule: struct and variant patterns follow the rules of tuple patterns. In a `match` on a struct, the subject is read and every name is an owned copy, so `match p { Person(name, tags) { ... } }` leaves `p` usable after the `match`, and the arm may move `name` and `tags` once each. `Person(name, tags) := p` moves `p`, as `(a, b) := t` moves `t`, and each name owns its field, so a later use of `p` is `SFR-E0028`, even when the pattern binds only some fields or none (`Person(name: _) := p`); a field of a stored value, `Person(name) := team.lead`, is a move out of `team` (`SFR-E0029`), and taking apart a borrowed struct, a borrowing loop's element, or a returned borrow is `SFR-E0034` (take apart `clone(p)`). `for Person(name) in people` moves `people`; `for Person(name) in &people` binds owned copies of each element's fields while `people` is frozen (`SFR-E0035`); a loop over `&mut people` cannot take its elements apart (`SFR-E0043`). Taking apart an outer struct inside a loop body moves it on every iteration (`SFR-E0030`). A constant struct is copied each time it is taken apart. The tests in `crates/sarfarc/tests/struct_patterns.rs` try each of these.

### Closures (v0.25)

A closure owns copies of what it captures. When the closure is made, each capture is used like an argument moved into a call: a value of a copied type (`int`, `bool`, `string` since v0.68, a function value, ...) is copied, and anything else is moved, so `names` is gone after `f := fn() -> [string] { names }` (`SFR-E0028` on a later use), and making such a closure inside a loop from a value declared outside it is `SFR-E0030`. In a call, a closure argument that captures `xs` next to `&xs` is `SFR-E0035`, as a move next to a loan always is.

The body is checked like a separate function, whose locals are the captures and the parameters. Every call binds a fresh deep copy of the captured values, so the body may move a capture out (return it, pass it on) and the next call has it again. A capture that the body assigns, or lends as `&mut`, is not copied: since v0.62 the closure holds a loan of it instead, under the rules of the next section. A capture that is not `mut` cannot be changed at all (`SFR-E0012`, `SFR-E0033`).

A closure that changes nothing never holds a loan. Capturing a borrow is `SFR-E0060`, and a function type's result cannot be a borrow (`SFR-E0031`), so a function value can be stored anywhere and outlive any block. Borrow parameters of a function value are loans for one call, checked at that call like those of any function. A closure parameter whose type is inferred from such a function type (v0.45), `fn(v) { len(v) }` for `fn(&[int]) -> int`, is a borrow parameter like a written one: it cannot be moved out of (`SFR-E0034`), captured (`SFR-E0060`), or lent as `&mut` unless it is `&mut` (`SFR-E0033`). Function values themselves are immutable and copied; copies share the captured values, which no one can change.

A method or associated function named through its type, `Point.norm` (v0.50), is a function value like a declared function: it captures nothing and holds no loan, and its receiver is an ordinary first parameter, checked at each call by its type. `norm(&p)` lends `p` for the call as `p.norm()` does; for a by-value `self`, `pair := Point.into_pair` and `pair(p)` move `p`, so a later use of `p` is `SFR-E0028`; for `&mut self`, the call needs `&mut c` of a mutable `c` (`SFR-E0033`). Where a function named as a value takes `&T` and is used as a `fn(T)` (`map(&points, Point.norm)`), each call moves its argument in, a copy made by the caller, and the function borrows that value for the call; nothing outlives the call. A `&mut T` parameter is never used this way (`SFR-E0008`), so a function value cannot change a copy and lose the change. `value.method` without a call is a bound method since v0.65, below.

### Closures that change their captures (v0.62)

```sfr
main {
    xs := [1, 2, 3, 4]
    mut total := 0
    big := count(&xs, fn(x) {
        total = total + x
        x > 2
    })
    echo("{big} {total}")      (* 2 10 *)
}
```

A closure **changes** a capture when its body assigns it, assigns a part of it, or lends it as `&mut` (a `&mut self` method and `for v in &mut capture` included). Such a capture is not copied into the closure. Making the closure lends the local to it, exactly as `&mut total` written at the same place would, and inside the body the capture is that `&mut` loan: reading it copies the value, assigning it writes the caller's local, and moving it out is `SFR-E0034`. The interpreter does the same: it stores a loan of the caller's slot in the closure, so each call reads and writes the local itself.

The rules that make this safe:

18. **Only a `mut` local.** The local must be declared `mut` (`SFR-E0012`, `SFR-E0033` otherwise), and it must be owned: a borrow is still never captured (`SFR-E0060`), so a closure never holds a loan of a loan.
19. **Only straight into a call that only calls it.** The closure must be written as an argument of a call of a declared function (a method of a type included), and that function's parameter must be *call-only*: written as a function type, and in the body only called, `f(x)`, or passed, by itself, to a call-only parameter of a declared function. Any other place is `SFR-E0088`: a binding, a `return`, a field, an element, a closure called where it is written, a function value's argument, a trait's method (through a bound or a `dyn`, whose implementation is chosen later), a parameter of a type parameter's type, and a parameter the function may keep, by binding, returning, storing, or capturing it, passing it to a function value, or passing it to itself as an argument. The checker finds the call-only parameters of the whole program first, as the largest set that obeys the rule, so a function may pass its parameter to itself.
20. **The loan is one argument of that call.** It is checked as `&mut total` would be in that argument (rule 3): no other argument of the call may mention `total`, including another closure that reads it (`SFR-E0035`); two closures that both change it are `SFR-E0089`. It is also blocked by a loan that is live around the call, from a loop over `total` or a borrow local of it (rules 5, 9, and 15), and, since nothing moves, making the closure inside a loop is fine.

**Why this is sound.** A `&mut` argument is safe because the loan cannot outlive the call and nothing else reaches the owner while the call runs. Both hold for the closure's loan:

- *It cannot outlive the call.* The closure is never bound to a name in the caller (rule 19), so the only copies of it are the callee's call-only parameters. By the definition of call-only, the callee can only call it or pass it to another call-only parameter, which can do no more; none of these stores, returns, or captures it, and SARFAR has no global variables, no stored references, and no concurrency. So when the call returns, no copy of the closure is left anywhere, and the loan ends with the call, as any call's loan does (see "Borrows are second-class").
- *Nothing else reaches the local during the call.* The caller is suspended inside the call. The other arguments were checked not to mention the local (rule 20), and the callee cannot name the caller's locals. So the closure is the only path to the local. The closure cannot run inside itself: that would need it as an argument of its own call or of another function value, and either makes the parameter not call-only. Two closures holding the same local are refused (`SFR-E0089`). So at most one call of the body runs at a time, and while it runs, its loan is the only way to the local, which the body uses under all the usual rules for a `&mut` loan.
- *Nested closures* follow the same rules from the inside: a closure inside the body that changes the local re-lends the outer closure's loan, which is again confined to one call, and a closure that is kept and changes the local is `SFR-E0088` wherever it is.

A closure that changes only its own locals, or those of a closure it is inside, holds no loan from outside and may be kept as before. Method values (v0.50) and trait objects (v0.56) are unchanged: neither captures anything. A function value that is not a closure literal is never a changing closure, except a bound `&mut self` method (v0.65), which is one (rule 23).

**Why not a capture list.** An explicit list, `fn [mut total](x) { ... }`, was considered. It would say which captures change, which the checker already knows from the body, and it would not make a kept closure safe: the loan would still have to end with the call. The smaller design adds no syntax and refuses every closure that could outlive its loan. **Why no `each`.** A closure, like every function, has a result type, so a closure for `each(&xs, fn(x) { ... })` would need a function type without a result, a change to the function syntax of `grammar.md` that this version does not make. `count`, `fold`, `map`, `any`, and a `for` loop cover the uses.

### Bound methods (v0.65)

```sfr
main {
    home := Point(x: 1, y: 1)
    near := home.dist              (* holds a copy of `home` *)
    echo(home)                     (* `home` is still here *)
    mut tally := Tally(seen: 0)
    echo(times(3, tally.bump))     (* lends `tally` for this one call *)
    f := tally.bump                (* SFR-E0088: it would keep the loan *)
}
```

`p.m` without a call is the closure `fn(a, ...) { p.m(a, ...) }` (see `types.md`), so it follows the closure rules above, with one addition for `&self`. The receiver must be a local or fields of one, so what the value holds is fixed when it is made (`SFR-E0091` otherwise); the local the place starts from is the capture. By `self`:

21. **`self: &T` holds a copy.** The local is read when the value is made, as `clone(p)` would read it, and the value holds that deep copy. The local is not moved (it stays usable, `SFR-E0028` does not apply), and it may be a borrow, a `&T` or `&mut T` parameter, a borrow local, or a loop variable: the copy is taken through the loan while the loan is live, and the value holds no loan afterwards. So the value is a closure that changes nothing and holds no loan, and may be bound, returned, stored in a struct or an array, and called after the local has changed or gone; it sees the receiver as it was when the value was made. Because the method takes `&T`, it cannot change the copy, so taking a copy loses nothing a loan would have kept.
22. **`self: T` moves the receiver in**, as any capture is moved (or copied, for a copy type): a later use is `SFR-E0028`, and making the value in a loop from a local outside it is `SFR-E0030`. Each call works on a fresh copy, as for any closure. A borrow cannot be moved in: `p.into_pair` for `p: &Point` is `SFR-E0060`.
23. **`self: &mut T` holds a `&mut` loan, for one call.** The method changes the receiver, so the closure changes its capture, and rules 18 to 20 apply unchanged: the local is `mut` (`SFR-E0033`) and owned (a borrow is `SFR-E0060`), the value is written straight as an argument for a call-only parameter (`SFR-E0088` anywhere else: bound, returned, stored in a struct, an array, or a map, passed to a function that may keep it), no other argument of that call mentions the local (`SFR-E0035`), and two such values for one local in one call are `SFR-E0089`. The message names the bound method: "the bound method `c.bump` changes `c`".

**Why this is sound.** Rules 22 and 23 add nothing: the value *is* a closure capturing the local, and the move checker and the interpreter see exactly that closure. Rule 21 differs from a closure capture only in that the local is read instead of moved; the interpreter copies the value into the closure (it does not take it), so the local and the value own separate values, and no later write to either reaches the other (the test `attack_a_copy_of_a_borrowed_receiver_does_not_alias_its_owner` changes the owner after the value outlived the loan it was made through). A borrowed receiver is only read while its loan is live, at the point the value is made, like any read of a borrow. Since the value holds no loan, it cannot let a loan escape, which is what references being second-class requires.

**Why copy for `&self`.** The alternatives were a shared loan confined to one call, like rule 23, or a move. A loan would forbid `size := home.norm`, the most common use, and needs a second kind of call-only capture; a move would make `map(&stops, home.dist)` consume `home`. A copy is what `clone(home).dist` would mean if that receiver were allowed, it is never observable as different from a loan for a method that cannot change its receiver, and its cost is one deep copy when the value is made. For a field path, `game.player.norm`, the copy is of the whole local `game`, as a closure capture would be: a later release may narrow it to the field.

### Contract clauses only read (v0.74)

A `requires`, `ensures`, or `invariant` clause is checked on every call, every `return`, and every value built, so it must leave everything as it found it. The move checker reads each clause before the function's body, with the parameters live, and for an `ensures` with `result` too, a local of the return type (the `T` of a `Result[T, E]`). In a clause:

- a move of a parameter, a field, `result`, or any other name is `SFR-E0106`, not a move: `requires total_of(xs) > 0` with `total_of(xs: [int])` would take `xs` away from the body. Lend it (`&xs`), or read a part (`len(xs)`, `xs[0]`, `p.amount`). A closure in a clause that uses a moved type captures it by move, so that is refused too; a closure over copied values (`fn(p) { p <= cap }` with an `int` `cap`) is fine.
- a `&mut` loan is `SFR-E0106`: `push(&mut xs, v)`, `sort(&mut xs)`, a method with `self: &mut`, and a closure that changes a capture.
- a function value from outside the clause, a parameter or one read out of a field or an element, called or passed on, is `SFR-E0106`. It may be a closure that changes a local of the caller (v0.62), which the clause would then run. For the same reason a clause cannot reach a function that calls a function value other than its own parameter (`contracts::check_effects`): everything a check runs is then a closure written in the clause or a declared function.

Inside a closure written in the clause, the closure's own parameters and locals follow the usual rules. Everything a clause is allowed to do is a read, so checking a clause changes no binding's state, and the body is checked as if the clauses were not there.

When the program runs, the `requires` clauses run in the function's own frame. For the `ensures` clauses, each parameter they name is copied on entry into a slot the body cannot name: a deep copy of a value passed by value (the body may move it or shadow its name), and the loan itself of a `&T` or `&mut T` parameter (a `&T` cannot change during the call; a `&mut T` is read as the function leaves it). At a `return`, the value and those copies are handed to the clauses, and the value goes on to the caller only when they all hold; for a `Result`, the value inside `Ok` is taken out, checked, and put back. An invariant is checked with each field it names lent from the value itself, so nothing is copied.

### Structs with an invariant (v0.74)

An invariant is checked when a value is built and after an assignment to one of its fields or to a place inside one, for every struct with an invariant that the place is inside. An assignment through a `&mut` borrow of the whole struct (a parameter, a `&mut` loop variable, a closure's capture) is such an assignment, and is checked where it writes.

A `&mut` loan of a part of such a struct is the one way to change it that is not an assignment: `push(&mut entry.lines, x)`, `sort(&mut entry.lines)`, `entry.index.insert(k, v)`, `for line in &mut entry.lines`, `r := &mut entry.lines`, `return &mut entry.lines`, and a `self: &mut` method called on a field. Each is `SFR-E0106`. The rule is on the place: a `&mut` borrow whose place goes through a field of a struct that has an invariant, at any depth (`&mut book.entries[0].lines`, `&mut t.0.memo` for a tuple that holds one). The whole struct may be lent, `&mut entry` and `&mut entries[0]`, since code that holds that loan can only change the struct by assigning its fields. Change a copy and assign the field whole, or build a new value with `..base`.

## Borrows

A borrow lends a value, or one element of an array, without moving it. There are two kinds, written where the value is lent:

| Written at the use | Parameter type | The callee may |
| --- | --- | --- |
| `&x` | `&T` | read `x` |
| `&mut x` | `&mut T` | read `x`, assign it (`p = ...`), and assign its elements (`p[i] = ...`) |

```sfr
total(xs: &[int]) -> int {
    mut sum := 0
    for x in &xs {
        sum = sum + x
    }
    return sum
}

double_first(xs: &mut [int]) -> int {
    xs[0] = xs[0] * 2
    return xs[0]
}

main {
    mut nums := [3, 4]
    echo(total(&nums))        (* 7 *)
    double_first(&mut nums)
    echo(nums)                (* [6, 4] *)
}
```

### Borrows are second-class

A borrow is never a value you can keep. That is the whole design, and it is why there are no lifetime annotations:

- `&T` and `&mut T` are only legal as the **whole type** of a function parameter, a return type, or (v0.7) a local binding (`SFR-E0031` inside other types: `[&int]`, `-> [&int]`).
- `&x` and `&mut x` are only legal **directly as a call argument**, as the **source of a `for` loop**, as the **initializer of a local** (v0.7), or as the value of `return` in a function that returns a borrow, and only on a **place**: a name, or a name followed by indexes (`xs[i]`, `grid[r][c]`). Anything else is `SFR-E0032`: `[&x]`, `echo(&x)`, `&(1 + 2)`, `&f()`. A call argument is one wherever the call is written, also for a built-in that only reads it (v0.72: `for i in 0..len(&key)`), where `&x` is simply the read of `x`.
- Since v0.72 two shared borrows need not be written, and are the same loans as the written ones: a place passed where a parameter is `&T` (`total(xs)` is `total(&xs)`), and the source of a `for` loop that is a borrow or a place inside one (`for x in xs` is `for x in &xs`). The type checker writes the `&` into the program the move checker and the interpreter read, so every rule below applies to them unchanged. `&mut` is never implicit, except for the receiver of a built-in written as a method that changes it (`xs.push(v)`), which is how a `self: &mut T` method already takes its receiver.

SARFAR has no global variables, so a function can only reach a caller's value through a parameter. A loan made for a call therefore ends when the call returns (or, for a returned borrow, when the enclosing expression finishes), and a loan made for a loop ends when the loop ends. Nothing can outlive its owner, and the checker never has to reason about lifetimes. A closure that changes a capture (v0.62) holds a loan too, and is held to the same place, straight as a call argument (rule 19), so its loan also ends when the call returns.

Inside the callee, a borrowed parameter reads like the value it points at: `p + 1`, `"{p}"`, `p == q`, `p[i]`, and `clone(p)` all work. It can be lent again, `&p` for a `&T` or `&mut p` for a `&mut T`, and the new loan points at the original owner.

### Rules the checker enforces

1. **`&mut` needs a mutable owner.** `&mut x` needs `mut x`, or `x` must itself be a `&mut` parameter. Assigning through a `&T` parameter is also rejected (`SFR-E0033`).
2. **Nothing moves out of a borrow.** A borrowed array, struct, or other non-copy value cannot be passed by value, bound with `:=`, or returned (`SFR-E0034`). Use `clone(p)`, or pass `&p`. A loop `for v in p` over a borrow does not move it: since v0.72 it loops over the borrow, as `for v in &p` does (`SFR-E0034` until v0.71), and `v` is a borrow of each element. Borrowed values of a copied type, `int`, `bool`, and `string` (v0.68) among them, are copied as usual.
3. **`&mut` is exclusive within a call.** If one argument is `&mut x`, no other argument of that call may move `x`, lend it again, or hold a borrow of it (`SFR-E0035`), and when the `&mut` loan is not the first argument, no other argument may mention `x` at all. Since v0.72 an argument after a `&mut` first argument may read `x` into a value of its own (see "Arguments are evaluated first (v0.72)"). Two `&x` loans in one call are fine.
4. **A shared loan is not moved in the same call.** `f(&s, take(s))` is rejected (`SFR-E0035`). Arguments run left to right, so `f(take(s), &s)` is a use after move (`SFR-E0028`).
5. **A loop borrow freezes the array.** Inside `for v in &xs`, the body cannot assign `xs`, assign `xs[i]`, or pass `&mut xs` (`SFR-E0035`). The loop variable `v` is itself a borrow: read it, or `clone(v)` to keep it. An element of a copied type is kept with a plain copy, `w := v`, so a `string` element needs no `clone` since v0.68. With a tuple pattern, `for (a, b) in &xs` (v0.37), or a struct pattern, `for Point(x, y) in &xs` (v0.66), the names are owned copies of the element's parts instead, which the body may move; `xs` is still frozen. A name that shadows `xs` inside the body is a different binding and is not frozen.
6. **A moved value cannot be borrowed** (`SFR-E0028`), and borrowing is not a move, so borrowing an outer value inside a loop is fine (no `SFR-E0030`).

### Arguments are evaluated first (v0.72)

```sfr
mut totals := {"a": 1}
totals.insert("a", totals.get("a").unwrap_or(0) + 4)    (* {"a": 5} *)
mut xs := [10, 20]
xs.push(xs.len())                                         (* [10, 20, 2] *)
```

24. **A read after a `&mut` first argument does not overlap it.** When the first argument of a call, or the receiver of its method, lends `x` as `&mut`, a later argument may *read* `x`. A read is one of two things: a plain read, which copies the value or the part read (`xs[0]`, `len(xs)`, `acct.balance`, a closure's or a bound `&self` method's copy of a capture); or a shared loan of `x` made inside a call nested in that argument, when a call around the loan and inside the argument returns an owned value (`totals.get("a")`, `peek(&totals, "a") + 1`). Everything else next to the `&mut` loan is `SFR-E0035`: a move of `x`, a second `&mut` loan, a closure that changes `x`, a borrow of `x` passed to the call itself (`f(&mut x, &x)`), a borrow that a nested call returns, read or passed on (`push(&mut xs, first(&xs))`: conservative, see below), an assignment (rule 25), and any mention at all when the `&mut` loan is not the first argument (`swap(len(xs), &mut xs)`). A built-in that only reads its arguments is a call like any other for this rule: `xs.contains(xs.pop())`, `contains(xs, pop(&mut xs))`, and `xs.slice(0, xs.push(7))` are `SFR-E0035`, because the array is read into the first argument before the later one changes it, and the built-in would then work on the array as it was; `max(xs.pop(), xs.len())` is accepted, since the change is in the first argument and is done before the second is read. From v0.10 to v0.71 the arguments of a reading built-in were not checked against each other, so `contains(xs, pop(&mut xs))` was accepted and answered for the array before the `pop`. The fix of this `SFR-E0035` takes one argument out of the call, as it is written: `changed := xs.pop()`, then `xs.contains(changed)`.
25. **An assignment inside an argument conflicts with a loan of the same call.** A statement in an argument, in a branch of an `if` or `match` used as a value, that assigns `x` (`xs = [1]`) or assigns into it (`p.items = []`, `xs[0] = 1`) is `SFR-E0035` when another argument of the call holds a `&mut` loan of `x`, or a `&` loan that is still alive when the call begins.

**Why rule 24 is sound.** The interpreter evaluates the arguments left to right and starts the callee only when all of them are values. A loan is the owner's name and a path into it, made when its argument is evaluated; making it checks its indexes and changes nothing. So between the `&mut` loan of the first argument and the callee's first step, the only code that runs is the later arguments, and rule 24 lets them do two things with `x`. A plain read copies: the argument's value shares nothing with `x`. A shared loan inside a nested call that returns an owned value is over when that call returns, because nothing owned can hold a borrow: references are second-class, a type argument is never a borrow (`SFR-E0031`), and a closure never captures one (`SFR-E0060`). Neither changes `x`, so the path the `&mut` loan was checked against (rule 8) is still valid when the callee uses it, and when the callee runs, its `&mut` loan is the only way to `x`: the other arguments are values that own what they hold. What would break this is exactly what stays refused: a move empties the slot the loan names (`SFR-E0025` at run time otherwise), a second `&mut` or an assignment could resize what the first loan points into, and a borrow passed to the callee would alias its `&mut`.

**What is conservative.** A borrow returned by a nested call is treated as alive in the enclosing call (rule 12) even when the enclosing parameter takes a copy of it, so `push(&mut xs, first(&xs))` is refused though the value is copied before `push` runs. Only the first argument is taken last: `swap(len(xs), &mut xs)` is refused though `len(xs)` is evaluated even earlier. Both could be accepted later.

**The hole rule 25 closes.** Until v0.71 an assignment was not a mention, so `inc(&mut xs[5], if c { xs = [1] 0 } else { 1 })` was accepted: the loan of `xs[5]` was made and checked, `xs` was then replaced by a shorter array, and `inc` wrote through a path that no longer existed. The interpreter stopped with `SFR-E0025` ("loan of `n` outlived its owner"); no wrong value was produced, but the checker's promise is that this cannot be reached. The tests in `crates/sarfarc/tests/friction.rs` try it with `&mut` and `&`, and through a field.

### Loans and the currency in the type (v0.75)

26. **A `&mut` loan keeps the currency exactly; a shared loan follows what it lends.** `money[EUR]` and plain `money` are different types (`types.md`, "The currency in the type"). A value of the first goes where the second is wanted, and that is sound for a value that is moved or copied, since nothing is left behind that still calls it euros. A `&mut` loan leaves the owner behind: the callee writes through the loan and the owner reads what it wrote. So `&mut xs` of a `[money[EUR]]` is not accepted where a `&mut [money]` is wanted (the callee could push dollars into an array its owner calls euros), and `&mut xs` of a `[money]` is not accepted where a `&mut [money[EUR]]` is wanted either; both are `SFR-E0008`, and the fix names the declaration to change on either side. This holds for every type inside the loan, for the variable of a `for x in &mut xs` loop, whose type is the element's, and for a closure that changes a local it captures, which writes the local at its own type. A shared loan is only read, so `&xs` of a `[money[EUR]]` goes where a `&[money]` is wanted freely, and `&xs` of a `[money]` where a `&[money[EUR]]` is wanted is checked through the loan when it is made (`SFR-E0108`): nothing can change `xs` while the loan lives (rules 5 and 15), so what was checked stays true.

### JSON built-ins read (v0.77)

27. **`to_json` and `to_json_numbers` read their value; `from_json` makes a new one.** `to_json(v)`, `v.to_json()`, and `to_json(&v)` read `v` as `to_string` does, whatever its type: nothing is moved, the value stays usable, and `to_json(&mut v)` is `SFR-E0032`, since nothing is changed. `from_json(text)` reads a `string`, which is copied, and returns a value that nothing else owns: no part of it is shared with the text, with a default value of the struct (a default is computed when a decoded struct leaves its field out, and each such struct gets a fresh copy, as a literal does), or with another decode. While the invariants of a decoded value are checked, the value is in a place of its own that no name of the program reaches, and the clauses see its fields through loans, as they do for a literal; a clause only reads (`SFR-E0106`).

### Borrows passed on, and options read in place (v0.81)

28. **A `&mut` borrow handed to a built-in is lent again for that call.** `push(rows, v)` with `rows: &mut [T]` is checked and run as `push(&mut rows, v)`, so every rule above holds for it unchanged: `push(rows, pop(rows))`, `for x in rows { push(rows, x) }`, and a use while another borrow of `rows` is alive are `SFR-E0035`. Nothing changes that no `&mut` was written for: the caller wrote one to lend the array to `rows`, or the line that made the borrow local did. An owned array still needs its `&mut` (`SFR-E0008`), and a function of the program is still called with `&mut rows`.
29. **`l.paid.unwrap_or(zero)` reads a copied payload.** Rule 2 refuses it because `unwrap_or` takes its option whole. Where everything in the option is of a copied type, a copy of it shares nothing with the place, so the call gets one, exactly as `clone(l.paid).unwrap_or(zero)` does, and the place keeps its value. A payload that moves keeps `SFR-E0029`. So does a function value: a contract clause must see where one comes from.

**What the fix of a moved value says.** The fix of `SFR-E0028` and `SFR-E0030` is a `clone` and the line it goes on. From v0.81 to v0.91 it could also be to declare the parameter of a function that only reads the value as a borrow. Rule 30 made that unnecessary.

### What a function only reads stays (v0.91.1)

30. **A by-value parameter that its function only reads is lent.** A function that takes `weights: [decimal]` and only reads it leaves the list to its caller:

```sfr
spread(total: money[EUR], weights: [decimal]) -> [money[EUR]] {
    return allocate(total, weights)
}

main {
    weights := [1d, 2d]
    echo(spread(money(90.00d, "EUR"), weights))
    echo(spread(money(9.00d, "EUR"), weights))    // SFR-E0028 until v0.91
}
```

**No rule above is weaker for it, and the two checkers decide.** When a program is refused because functions took a value that is used again, or that is not the caller's to give (`SFR-E0028`, `SFR-E0029`, `SFR-E0030`, `SFR-E0034`, `SFR-E0035`), it is type-checked and move-checked once more, with those parameters as borrows: each body is checked as if the parameter were written `&[decimal]`, and each call lends the place it is given. If both checkers accept the program that way, that is the program, and it runs with the loans they checked. If not, the parameter that a body does more than read with is taken by value again, and so is every one that is handed on to it. A program that is accepted as it is written is never looked at again, so it means and costs what it did.

So these still use the value up, and a later use is still refused: returning the parameter, on any path; storing it in a struct, a list, a map, or a variant; binding it to another name; capturing it in a closure; handing it to a function value, or to a function that does one of these; and taking its elements apart for good, `for row in rows { kept.push(row) }`. What only reads is what a borrow allows: `len`, an index, a field of a copied type, a loop, a comparison, `match`, `clone`, a contract's clause, and a call of a function that only reads. A `match` copies what it binds, so an arm may keep or return that copy. A loop over the parameter itself, `for x in xs`, is one over a borrow then, so the function may use `xs` after it, too.

**While the function runs the value is lent,** with every rule of a loan: another argument of the call may not change it (`f(xs, &mut xs)` is refused), and the body cannot write to it, as it never could to a parameter.

**It holds in one file.** A call from another file moves what the declaration says, since that file sees the declaration and not the body, and a change in the body must not break it. The same goes for a method of a trait. A function that returns a borrow keeps its parameters as they are declared. A value without a name, `spread(total, [1d, 2d])`, goes in as before, and so does an argument of a function used as a value (`f := spread`).

**What to declare.** `&[decimal]` still says more: it holds for every caller, and a later change of the body that keeps the list is an error in the body, not at the calls. A by-value parameter does not promise that a value is used once; a function that has to use one up must keep it or change it.

**Limits.** The program is checked at most 16 more times, and one that would take more is refused as it was, or for the function whose parameters could not be told apart in that time. Most take one: what a function hands on is followed first. The worst program found takes about ten times as long to check as it did.

### Element borrows and `&mut` loops (v0.5)

```sfr
inc(n: &mut int) -> int {
    n = n + 1
    return n
}

main {
    mut grid := [[1, 2], [3]]
    inc(&mut grid[1][0])          (* [[1, 2], [4]] *)
    for row in &mut grid {
        for c in &mut row {
            c = c * 10            (* writes grid in place *)
        }
    }
    echo(grid)                    (* [[10, 20], [40]] *)
}
```

7. **An element loan is a loan of the whole array.** `&xs[i]` and `&mut xs[i]` follow the same rules as `&xs` and `&mut xs`, so `f(&mut xs[0], &xs[1])` is `SFR-E0035` even though the elements differ. This is conservative; telling disjoint elements apart needs index analysis the checker does not do.

**Field loans (v0.12).** Rule 7 covers fields too: a field loan is a loan of the whole value. `&p.x`, `&mut p.items`, and `&mut shape.corners[0].y` lend `p` or `shape` as a whole, exactly like an element loan. So `both(&mut p.x, &p.y)` is `SFR-E0035`, and under `r := &mut p.x` nothing else may mention `p` until `r`'s last use. `push(&mut p.items, v)` needs `p` to be `mut` or a `&mut` parameter. Splitting a loan by field is not implemented.

8. **The index is checked when the loan is made.** `inc(&mut xs[5])` on a one-element array is the runtime error `SFR-E0021` before the call runs. While the loan exists no one can resize the array, so the loan stays in bounds.
9. **`for v in &mut xs` hides `xs`.** The body may not mention `xs` at all, not even to read it (`SFR-E0035`). `v` is a `&mut` loan of the current element: assign it (`v = ...`), assign its elements (`v[i] = ...`), or lend it on (`&mut v`). Moving `v` is `SFR-E0034`. `xs` must be `mut` or a `&mut` parameter (`SFR-E0033`).

Exclusivity is checked between the arguments of one call, not across a whole expression. `xs[bump(&mut xs)]` is accepted: evaluation is left to right, so `xs` is read (and copied) before `bump` runs, and the index applies to that copy. This is safe, but it can surprise. Prefer computing the index into a local first. A later release may reject it.

### Returning a borrow (v0.6)

```sfr
first(xs: &[string]) -> &string {
    return &xs[0]
}

slot(xs: &mut [int], i: int) -> &mut int {
    return &mut xs[i]
}

main {
    names := ["ada", "linus"]
    echo(first(&names))           (* ada *)
    mut counts := [0, 0]
    inc(slot(&mut counts, 1))     (* counts is [0, 1] *)
}
```

10. **A returned borrow points into a borrowed parameter.** In a function returning `&T` or `&mut T`, every `return` is `&param`, `&param[i]...`, or a call to another borrow-returning function whose borrowed arguments are themselves rooted in parameters. `return &local` is `SFR-E0036`: the local is dropped when the function returns. A `&mut` result needs a `&mut` parameter (`SFR-E0033`). A bare `return param` is `SFR-E0008`, with `&param` as the suggested fix.
11. **The caller reads it or passes it on, and nothing else.** `echo(first(&xs))`, `first(&xs) == "a"`, `"{first(&xs)}"`, and `show(first(&xs))` (to a `&` parameter) are fine, and so is copying a value of a copied type out of it: with an annotation (`n: int := slot(&mut xs, 0)`), or, for a `string` since v0.68, by passing it by value (`keep(first(&xs))`) or putting it in an array literal. Since v0.7, `n := slot(&mut xs, 0)` without an annotation keeps the loan in a borrow local instead (rule 13). Putting a non-copy result (a `&[string]`, a `&Point`) in an array literal, passing it by value, or looping over it is `SFR-E0034`; wrap the call in `clone(...)` instead.
12. **It extends the original loan to the enclosing call.** The borrowed arguments of the inner call count as mentions in the outer call, so `peek(slot(&mut xs, 0), &xs)` is `SFR-E0035`.

Reading an element of a returned borrow is a read: `echo(row(&grid, 0)[1])` works, and so does `clone(row(&grid, 0)[1])`. A call statement that discards a returned borrow (`first(&names)` on its own line) moves nothing.

Why this is sound without lifetimes: a returned borrow points at a value the caller lent (or that the caller's caller lent), the caller is still running, and the borrow is in one of three places.

- *Read where it is written*: an operand, an index, an interpolation, an `echo`, the subject of a `match`, an argument a parameter takes by value. The interpreter copies the value the borrow points at as soon as the call returns, so the loan is over there, and whatever runs later in the same expression works on that copy. A statement can run later in the same expression, in a branch of an `if` or `match` used as a value: `first(&nums) + if c { nums = [1] 0 } else { 0 }` is accepted, and adds the element read before the assignment.
- *Passed on as an argument*, to a `&` parameter or to a built-in: the loan lasts for the enclosing call. Rule 12 counts it against every other argument of that call, and rule 25 (v0.72) against an assignment inside one, so `contains(row(&grid, 1), if c { grid = [] 3 } else { 0 })` is `SFR-E0035`.
- *Kept in a borrow local* (rule 13): the owner is frozen until the local's last use (rule 15).

Until v0.71 this paragraph said that no statement runs while a returned borrow exists. That was not true of the first two cases; the first is safe because of the copy, and the second needed rule 25.

### Borrows stored in locals (v0.7)

```sfr
main {
    mut grid := [[1, 2], [3, 4]]
    {
        cell := &mut grid[1][0]
        cell = cell * 10
        cell = cell + 1
        echo(cell)          (* 31 *)
    }                       (* the loan on grid ends here *)
    grid[0] = [0, 2]        (* grid is usable again *)
}
```

13. **A local can hold a borrow.** `r := &place`, `r := &mut place`, and `r := f(...)` where `f` returns a borrow make `r` a *borrow local*. A type annotation `r: &T := ...` is allowed. To copy the value out instead, write the owned type: `n: int := slot(&mut xs, 0)`.
14. **The loan lasts until its last use (v0.9).** A borrow local's loan ends after the last statement of its declaring block that mentions it, or mentions a borrow local made from it (`r2 := &mut r`, `x := &mut r[0]`, `s := f(&r)`). A mention anywhere inside a statement counts, so a borrow used inside a loop keeps its loan for the whole loop, and one used in one branch of an `if` keeps it until the `if` ends. In v0.7 the loan lasted to the end of the block; a bare `{ ... }` block still ends one early, and a borrow local declared in a loop body still ends with each iteration.

    ```sfr
    mut xs := [1, 2]
    r := &mut xs[0]
    r = 5
    xs[1] = 7          (* fine: r is not used again *)
    ```
15. **The owner is frozen while the loan lives.** Under `r := &xs`, `xs` may be read but not assigned, assigned into, lent as `&mut`, or moved. Under `r := &mut xs`, `xs` may not be mentioned at all. All of these are `SFR-E0035`. A borrow local holding a returned borrow freezes every binding lent to that call.
16. **A borrow local cannot escape or be re-pointed.** Putting it in an array or binding it by move is `SFR-E0034`, `return r` is `SFR-E0008` and `return &r` is `SFR-E0036` (return `&param[...]` directly), and `mut r := &x` is `SFR-E0031`. It can be read, written through (`&mut` only), lent on as `&r` / `&mut r`, and looped over with `for v in &r` / `&mut r`.

Why this is sound: the owner exists before the borrow local and lives in the same or an enclosing block, so it outlives the loan. Rule 15 removes every other way to reach the owner during the loan, and rule 16 keeps the loan inside its block. Functions still cannot see a caller's locals.

### `&mut` loops over maps (v0.51)

```sfr
mut stock := {"apples": [3], "pears": []}
for name, sold in &mut stock {
    push(&mut sold, len(name))      (* writes stock in place *)
}
echo(stock)                         (* {"apples": [3, 6], "pears": [5]} *)
```

17. **`for key, value in &mut m` hides `m`, as rule 9 hides `xs`.** The body may not mention `m` at all (`SFR-E0035`), so no entry is added, removed, or replaced while the loop runs, and every loan of a value stays pointed at a live entry. `value` is a `&mut` loan of the current entry's value with every right of the `v` in rule 9: assign it, assign its fields and elements, lend it on as `&mut value`, call its `&mut` methods, or loop over `&mut value`. Moving it is `SFR-E0034`. `key` is an owned, immutable copy of the key (`SFR-E0012`): a key changed in place would break the map's order. `m` must be `mut` or a `&mut` parameter (`SFR-E0033`). One name over `&mut m` is `SFR-E0011` (see `grammar.md`), and a set is never looped over as `&mut s` (`SFR-E0011`), since a value changed in place could break its order.

Why this is sound: it is rule 9 with entries for elements. The loop holds the only way to reach `m`, the body can reach one entry's value at a time through `value`, and a nested loop over `&mut value` lends only that value. Changing a value never moves or reorders an entry, because entries are ordered by their keys, which no one can write.

### How it runs

The interpreter stores a loan as the owner's scope position, its name, and a path for an element loan: positions for array elements and struct fields, and, since v0.51, keys for map values. Reads, assignments, and element assignments through a parameter follow the loan to the owner, so `&mut` really writes the caller's binding and nothing is copied back. `for v in &xs` iterates a copy of `xs`; rule 5 means no program can tell that apart from iterating in place. `for v in &mut xs` iterates the owner in place and lends each element as a loan with a path. `for key, value in &mut m` (v0.51) takes the map's keys when the loop starts, which rule 17 keeps valid, and lends each value as a loan whose path ends in its key. A returned borrow is the loan value itself; when the caller reads the result, the interpreter copies what the loan points at right after the call.

### Evaluation order

Indexes and the right-hand side run before the place they apply to. In `xs[i] = v`, `i` and then `v` run before `xs` is written. In `&xs[i]`, `i` runs before the loan is taken. The checker follows the same order, so a program that moves `xs` inside its own index or value (`xs[0] = drop(xs)`, `show(&xs[drop(xs)])`) is a use after move (`SFR-E0028`), found before the program runs.

## Guarantees

- An array, map, set, tuple, struct, enum value, or `dyn` value is not usable after it has been moved. That is a compile-time error (`SFR-E0028`).
- A loan never outlives its owner: a loan lives in a parameter, a loop, a returned temporary, or a borrow local whose block the owner encloses, and there are no globals.
- While a `&mut` loan exists, nothing else in the program can name the owner: not another argument of the call, and not the caller (which is suspended). While a `&` loan exists, the owner is not moved or written.
- The interpreter takes the moved value out of its slot, so two bindings do not observe one heap array after a move. A `string` is never taken out of its slot (v0.68): every use that is not a read copies it, so no two bindings share one string. The test `changing_one_string_never_changes_another` checks that.
- `clone` is a deep copy. Writing through one owner does not change the other. The test `clone_deep_copies_and_later_mutation_does_not_alias` checks that.
- `int`, `bool`, `string` (v0.68), and the other copied types may be copied freely, including elements read from an array.
- A value of a struct that has an invariant (v0.74) satisfies it whenever the program can read it: it is checked when the value is built and after every assignment into it, and the only other way to change it, a `&mut` loan of a part, does not compile.
- Checking a contract clause changes nothing (v0.74): a clause cannot move, lend as `&mut`, assign, do input or output, or call a function value it was given.
- There is no garbage collector and no `unsafe` in the compiler (`#![forbid(unsafe_code)]`) or in the language.
- There are no user-written lifetime annotations.

## Limitations

- References are second-class. A borrow local keeps a loan at most until the end of its block, and a reference cannot be stored in an array or a struct field (`SFR-E0031`) or outlive its block. Regions are later work.
- Loans of different fields of one struct are not split: `&mut p.x` and `&p.y` in one call conflict.
- Last use is measured in whole statements of the declaring block. `xs[0] = r` still conflicts when `r` borrows `xs`, even though `r` is read before the write, and `if r > 0 { xs = [9] }` keeps the loan through the whole `if` because its condition uses `r`.
- Implicit loans are shared and for places only (v0.72): `&mut` is always written, except for a name that already is a `&mut` borrow passed to a built-in (v0.81), and a value without a name is not lent to a `&T` parameter; bind it first.
- A borrow local cannot be returned, even when it borrows a parameter; return `&param[...]` directly.
- A returned borrow must root in a parameter directly; it cannot come from a `for` loop variable, even one that borrows a parameter.
- Only a place (a name and indexes) can be borrowed. `&(expr)` and `&f()` are rejected; bind a local first.
- Element loans are not split: two loans of different elements of one array in the same call conflict.
- A `for key, value in &mut m` loop (v0.51) cannot add or remove entries, even ones it has already passed: collect the changes and `insert` or `remove` them after the loop.
- `echo`, interpolation, comparisons, and element reads copy. They are not loans. Since v0.33 the interpreter copies only the element read from a variable (`xs[i]`, `p.f`); an element of a temporary still copies the temporary.
- One-sided moves and both sides of `&&` / `||` are rejected conservatively.
- A loop over `&xs` keeps its loan on every path, also one that returns: `for x in &xs { if x == 0 { return xs } }` is still `SFR-E0035`. Return a `clone(xs)`, or find the position in the loop and return after it. A borrow local likewise keeps its loan to its last use whatever path the code takes (v0.69 changed moves only).
- A loop that always runs at least once (`while true`, `repeat 3`) is still treated as one that may run zero times when its exits are joined.
- A non-copy element cannot be moved out of a stored array. There are no partial moves.
- Index assignment, including nested `name[i][j] = expr` (v0.8), writes in place and does not move the array. Each index is bounds-checked, outermost first. `len(x)` reads `x`.
- The host process can still run out of memory, and a `while` loop can run forever, unless the run sets limits: a step limit (v0.40, `--max-steps` of `sarfar run` since v0.79) and a memory limit (v0.79, `--max-memory`, `SFR-E0109`), which counts the program's values in a fixed model, not the process's memory (`security.md`). `--strict` and `sarfar mcp` always set both.
- Recursion is capped at 100000 heap frames by default (`SARFAR_RECURSION_LIMIT`). That cap is not the memory model.
- An invariant (v0.74) is checked after each assignment, so two fields that only hold together cannot be changed by two assignments; build the new value in one literal. And a part of a struct with an invariant cannot be lent as `&mut` at all, also by code that would keep the invariant.
- A function that a contract clause reaches may call a function value only when it is that function's own parameter and its body never rebinds the name (v0.74). A helper that binds a closure to a local and calls it, or calls one out of a field or a list, cannot be called from a clause (`SFR-E0106`), also when what it runs is harmless.
- Nothing here has been proved in a theorem prover. The interpreter is not a native code generator. These rules are what `check` and `run` implement today; they are not a proof that will survive LLVM unchanged.
- `unsafe` is out of scope. There is no escape hatch.

## Diagnostics

| Id | Meaning |
| --- | --- |
| `SFR-E0028` | Use of a moved value: an array, map, set, tuple, struct, enum value, or `dyn` value (a `string` until v0.67). `expected_type` is the binding's type. `actual_type` is `moved`. |
| `SFR-E0029` | Move of a non-copy element or field out of a stored array or struct. `expected_type` is `a copied type` (`int or bool` until v0.67). `actual_type` is the element type. Since v0.72 the fix offers `name := &place` or `for x in &place` where a borrow compiles, and always the `clone`. |
| `SFR-E0030` | Move, inside `repeat`, `for`, or `while`, of a non-copy binding declared outside that loop, on a path that reaches the loop's next iteration (v0.69: not one that ends in `return` or `panic` first). `actual_type` is `moved inside a loop`. |
| `SFR-E0031` | `&T` or `&mut T` inside another type, or a `mut` borrow local. |
| `SFR-E0032` | `&x` or `&mut x` used anywhere but as a call argument, a `for` source, a local's initializer, or a returned value, or on something that is not a place. |
| `SFR-E0033` | `&mut` of a binding that is not `mut`, or a write through a `&T`. |
| `SFR-E0034` | Move of a non-copy value (an array, struct, ...; a `string` until v0.67) out of a borrow. Not `for v in p` over a borrow, which borrows since v0.72. |
| `SFR-E0035` | A loan overlaps another use: a mention next to `&mut x` other than a read after a `&mut` first argument (rule 24, v0.72), a move next to `&x`, an assignment inside an argument next to a loan (rule 25, v0.72), a write to an array or map a `for` loop is borrowing, or any mention of a map a `for key, value in &mut m` loop is lending (v0.51). |
| `SFR-E0036` | A returned borrow that does not point into a borrowed parameter. |
| `SFR-E0060` | A closure that uses a borrow from outside it (v0.25). |

`push(&mut xs, v)` and `pop(&mut xs)` (v0.10) are ordinary `&mut` loans for these rules: they cannot run while another loan of `xs` is live, so no loan ever points past a resized array.

## Decision record: use-site `&` with second-class references

v0.3 left open whether borrows should be written at the use (`&x`) or declared on parameters (`ref` / `mut ref`). v0.4 takes both halves: the loan is written at the use, where a person or an agent can see it, and the type `&T` is only legal on a parameter, which is what makes parameter modes simple. v0.6 adds returned borrows without lifetime syntax, because a returned borrow is always tied to the function's borrowed parameters. v0.7 lets a local keep a borrow, with the declaring block as its region: the lexical lifetimes of early Rust, with no annotations. v0.9 ends each such loan at its last use, measured in statements, which is the core of Rust's non-lexical lifetimes without its control-flow graph. References still cannot live inside arrays or outlive their block; that needs regions and is left for later.
