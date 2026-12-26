# What IdyllBoot/ needs for `Num`

(For the port only: this file goes before the branch merges.)

This branch is on top of the prelude's (`docs/BOOT_PRELUDE.md`), so that list
comes first. What is new here is one pass before the lowering. The checker,
the renamer, the parser and the linker are unchanged.

## Std

Nothing to port, but what a program can now say:

- `Num`, in `Std.Num` and given by the prelude, is a trait of three
  superclasses and no method: `trait Add a => Sub a => Mul a => Num (a : Type)
  where`. Its record has three fields, all superclasses, and its instances
  have an empty body.
- `Integer` has the superclasses `Num` and `PartialOrd`, and `Floating` has
  `Num`. So in an instance's record `toInt`, `toFloat` and `fromInt` are now
  the fields after two superclasses, and `toFloat64` after one. Nothing in
  IdyllBoot/ counts them (`Elab.idl` asks for the traits by name).
- `Nat` has `Sub`, `Mul` and `Num`, and new names: `minusIs`, `timesIs`.
- `Std.Bytes`, `Std.Http` and `Std.Random` convert with `uint8FromInt` and the
  like where they have an `Int`, not `toUInt8`.

IdyllBoot/ has no instance of `Integer` or `Floating` of its own, and no
signature that asks for one.

## The new pass (`idyllic-cut/src/lower/wrappers.rs`)

`unwrapped`, called in `lower.rs` just after `prune` and just before
`pipes::direct`. It changes the Cut of any program that calls a small function
of a trait at a known instance, `toUInt8 k` among them, so the two compilers'
Cut differs until IdyllBoot/ has it.

An application is looked at if something it is given is an *instance*: an
`Opaque` whose recursive definition, at the top level, is a constructor given
all its parameters and fields, with at least one field, where each field
computes nothing: a lambda, or one of what the list at the end says. (One
being looked at already is none.) Everything the application is given is
rewritten first. Then, `called(head, args)`, with 200 steps for the whole
application, one spent at each `called`, and nothing done once they are spent:

1. `head` is a top-level `let`, a recursive definition that is not local, or
   a lambda. Its `n` leading lambdas are taken off, positions looked through.
   No lambdas, or fewer arguments than lambdas: it stays as it was.
2. The body is a `case` on a parameter that is given an instance, with one
   alternative, whose body is one of the variables it binds (a method or a
   superclass read off): the result is that field of the instance, given the
   rest of the arguments, and step 4 is done to it. What is under the field's
   lambdas has to be a body as step 3 has it.
3. The body is otherwise only applications of variables, constants,
   primitives and literals (positions looked through, erased parts and types
   left alone, no recursive definition that is local): the instances and the
   erased arguments are put in, the other parameters are left as `n` new
   variables, and step 4 is done to it. If it is then more than 24
   applications (`LARGEST`, erased parts not counted), or the order is not
   kept (below), the call stays as it was. Then the other arguments are put
   in.
   Any other body: the call stays as it was.
4. (`settled`) The arguments of an application are done first, inside out. If
   one of them is then an instance, the application goes to step 1. If its
   head is then a lambda (an instance wrote the method out), it goes to step
   1 too. If either gives nothing, the whole call that was being looked at
   stays as it was: no half of it is kept.

An erased argument is put in without its `Erased` note, since the note is
already round every place an erased parameter is used.

The order: of the arguments that compute anything, each has to be used exactly
once, in the order they were given, and before the body has called anything.
In an application, the head is met, then each argument; and something is
called once as many arguments are met as the head takes before it does
anything (its lambdas, or a native's parameters, arity and proofs, or a
primitive's arity), and again at each after that. A head that is not known is
called at each argument, any other at its last if it is given fewer than it
takes, and a constructor is never called until its last. A constant that
computes, where it is met, is a call too.

What computes nothing: a variable, a literal, a primitive, a type or something
erased, an instance, a constant that is no recursive definition, and a
recursive definition that is a lambda and not local.

If any call was changed, the program is pruned again, which drops the
instances nothing uses now.

## The tests

- `compiler/idyllic/tests/cut.rs`,
  `a_small_function_of_a_trait_at_a_known_instance_is_the_call_it_makes` and
  `a_small_function_of_a_trait_is_called_where_the_calls_it_makes_would_not_do_the_same`:
  what is changed, and what is left as it was.
- `compiler/idyllic/tests/numbers.rs`: `an_integer_is_a_num_and_ordered_..`,
  `a_type_of_ones_own_is_a_num_by_an_instance`,
  `a_nat_is_a_num_whose_minus_stops_at_zero`.
- `compiler/idyllic/tests/boot.rs`, once the prelude's part is in: it compares
  the two compilers' Cut.
