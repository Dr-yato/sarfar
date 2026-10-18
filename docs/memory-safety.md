# Memory safety (v0.3)

v0.3 is the first increment of roadmap phase 7. It is ownership with moves, plus an explicit `clone`. It is not a borrow checker, not a garbage collector, and not `unsafe`.

The pass is `crates/sarfarc/src/ownership.rs`. `sarfar check` and `sarfar run` run it after a clean typecheck and before the interpreter. A move error is a static diagnostic: the program does not start, and `run` leaves stdout empty. Human text and `--output json` are two views of the same diagnostic.

## What is copied and what is moved

| Type | Semantics |
| --- | --- |
| `int`, `bool` | Copy. Passing, assigning, or reading one leaves the original usable. |
| `string` | Move. The source binding is empty after the move. |
| `[T]`, including `[int]` and `[[int]]` | Move. The array value moves as a whole. An `int` or `bool` element read with `a[i]` is still a copy, and the array stays. |

There is no garbage collector. A value is dropped when its binding ends, when it is moved into a new owner and the previous owner is overwritten, or when an expression statement discards it. The interpreter stores a moved slot as empty. A later use of that slot is a bug in the checker (`SFR-E0025`), not a second user-facing error: the checker is supposed to reject it first.

## Where a move happens

These contexts move a `string` or an array. `int` and `bool` are copied in the same positions.

- The initializer of `:=`
- The right-hand side of `=`
- A function argument, left to right
- `return`
- An element of an array literal, left to right
- The array in `for x in array`
- An expression statement, which moves the value and drops it

`=` on a `mut` binding evaluates the right-hand side first, then writes the binding. That reinitializes it, so `s = s` and `s = take(s)` are legal: the move feeds the assignment.

## Reads that do not move

`echo`, string interpolation, comparisons, arithmetic, unary operators, `if` conditions, and `repeat` counts read a value. A read of a `string` or an array deep-copies it for that use and leaves the binding in place. This is not a borrow. There is no `&` yet, and a read cannot be stored.

`clone(expr)` is the explicit deep copy. `clone` is a keyword, not a method, because v0.3 has no methods. `clone(s)` has the same type as `s`. The operand is read, not moved.

```sfr
title := "SARFAR"
echo(title)            (* read; title is still usable *)
owned := clone(title)  (* second owner *)
```

## Indexing

Indexing a temporary may move an element out, because the temporary ends:

```sfr
echo([[1, 2]][0][1])
echo(["a"][0])
```

Indexing a stored array may copy an `int` or `bool` element. Moving a `string` or `[T]` element out of a stored array is `SFR-E0029`. Copy that element with `clone`:

```sfr
grid := [[1, 2], [3]]
echo(clone(grid[1])[0])
```

`clone(grid[1][0])` does not satisfy that rule: `grid[1]` is already a move of a non-copy element. Partial moves (a hole left inside an array) are not implemented. The whole array moves, or an element is copied with `clone`.

## Control flow

After `if` / `else`, a binding is still live only when it is live on both paths. A move on one side only makes the name moved after the `if`, including when there is no `else`. That rejects some programs a run would have survived. It does not accept a use that might be a use after move.

Inside `repeat` or `for`, moving a `string` or array that was declared outside that loop is `SFR-E0030`. The next iteration would see a moved value. A binding declared inside the loop, and the `for` variable, may be moved: each iteration starts fresh. Updating a copied `int` with `n = n + 1` is unchanged.

`for x in nums` moves `nums` once, before the body. The loop variable owns each element for that iteration. Later assignments to `nums` do not change the elements already taken, because `nums` has been moved. Copy first if the original is still needed:

```sfr
view := clone(nums)
for x in view {
    echo(x)
}
```

`&&` and `||` still short-circuit at run time. The move checker looks at both sides anyway. `false && take(s)` is treated as a move of `s` even though the call does not run. That can reject a program; it cannot hide a use after move.

## Borrows, deferred

Borrows are the next increment, not this one. The syntax to add is `&x` for a read-only loan and `&mut x` for an exclusive loan, written at the use. The loan is visible to a person and to an agent without a second declaration. Lifetimes stay lexical: the loan ends at the end of the statement or block that created it, and the programmer does not write lifetime parameters.

Parameter modes such as `ref` and `mut ref` are the alternative if a loan is only ever a parameter and is never stored. v0.3 does not pick that form. The open question is recorded at the bottom of this page.

Until borrows exist, sharing a `string` or an array means `clone`. Two exclusive borrows, and mutation while borrowed, are not expressible, so they are not rejected by a separate error. Mutation of a `mut` binding while another binding still holds a clone is ordinary: the clone is a different value.

## Guarantees

- A `string` or array is not usable after it has been moved. That is a compile-time error (`SFR-E0028`).
- The interpreter takes the moved value out of its slot, so two bindings do not observe one heap string or one heap array after a move.
- `clone` is a deep copy. Writing through one owner does not change the other. The test `clone_deep_copies_and_later_mutation_does_not_alias` checks that.
- `int` and `bool` may be copied freely, including elements read from an array.
- There is no garbage collector and no `unsafe` in the compiler (`#![forbid(unsafe_code)]`) or in the language.
- There are no user-written lifetime annotations.

## Limitations

- No borrows, no references, and no regions yet. The roadmap's "regions" item is not this release.
- `echo`, interpolation, and comparisons copy. They are not loans, and they cannot point at a value that is later mutated in place and observed through the read.
- One-sided moves and both sides of `&&` / `||` are rejected conservatively.
- A non-copy element cannot be moved out of a stored array. There are no partial moves.
- `name[i][j] = expr` is still a syntax error. Index assignment is one level, on a `mut` array, and it does not move the array.
- The host process can still run out of memory. v0.3 does not impose a heap limit.
- Recursion is capped at 100000 heap frames by default (`SARFAR_RECURSION_LIMIT`). That cap is not the memory model.
- Nothing here has been proved in a theorem prover. The interpreter is not a native code generator. These rules are what `check` and `run` implement today; they are not a proof that will survive LLVM unchanged.
- `unsafe` is out of scope. There is no escape hatch.

## Diagnostics

| Id | Meaning |
| --- | --- |
| `SFR-E0028` | Use of a moved `string` or array. `expected_type` is the binding's type. `actual_type` is `moved`. |
| `SFR-E0029` | Move of a non-copy element out of a stored array. `expected_type` is `int or bool`. `actual_type` is the element type. |
| `SFR-E0030` | Move, inside `repeat` or `for`, of a non-copy binding declared outside that loop. `actual_type` is `moved inside a loop`. |

## Open question

Should the next borrow syntax be `&x` / `&mut x` at the use, or `ref` / `mut ref` on parameters? Use-site `&` is the recommendation in this document because the loan is written where the value is consumed. Parameter modes are simpler if a loan can never be stored in a local.
