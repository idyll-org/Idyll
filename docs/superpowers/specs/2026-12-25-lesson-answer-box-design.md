# A live answer box in the lessons

Asked by Chris on 2026-12-24: "for the learning section just have an answer
box at the bottom rather than requiring :answer. And have the box be neutral
then red when input is wrong. Then green when it's correct. This should all
be live". Agreed detail ("yes that's good"): the box stays neutral while the
input is empty or half-typed, and turns red only for a complete answer that
is wrong, so it does not flash red on the way to a right one.

## Behaviour

A lesson that asks for a prediction (`predict`) shows a box above the prompt,
always, titled `answer`. What is typed in it is checked as it is typed:

- **neutral** (the default border) while it is empty, half-typed, or being
  checked;
- **red** when it is a complete answer and wrong, with a short reason in the
  box's title;
- **green** when it is right. The lesson is then marked done exactly as a
  right `:answer` marks it, with the same `done ✓` note above the box.

Red and green show, and a right answer marks the lesson done, only once the
box's text has stayed as it is for 350 ms (`BOX_SETTLE`), or the box is
left. Until then the box is neutral, so that an answer met on the way to
another does not flash: `y` on the way to `yes` (lesson 11 takes `y`), `2`
on the way to `20`, `Type` on the way to `Type 1`.

The box's state is also said in words in its title (`✓ right`, `✗ …`), so
that `--plain` shows it without colour.

## Keys

- `Tab` from the document goes to the box in a predict lesson (elsewhere it
  still goes to the prompt); `Tab` in the box goes on to the prompt. The
  predict lesson's normal-mode status line shows `: prompt` beside
  `Tab the answer box`.
- `Space L a` goes to the box from the document or the tree. A define or
  fix lesson's `Space L` menu leaves it out, as there is nothing to type in
  that box.
- `Esc` and `Enter` in the box go back to the document. Nothing needs
  entering: the answer is checked as it is typed.
- `:` from the document still goes to the prompt, and `:answer TEXT` still
  works there, for those used to it; the lessons and docs point to the box.

## When an answer is complete

- **A type** (`Answer::Typed`): the worker first declares
  `check0 : (A) -> (A)` with `check0 x = x`. The answer is not complete, and
  the box stays neutral with the checker's reason dim in its title, when
  that leaves a goal, or fails only in the ways text on the way to an answer
  fails: the text stops in the middle (a bracket still open, an operator
  with nothing after it, as `Nat ->`), a name is not in scope but begins one
  that is (`Ve` on the way to `Vec`, `Bo` on the way to `Bool`; the built-in
  types count), or a type mismatch is only a type still short of arguments
  (expected `Type`, but it has type `Type -> Type`, as `Vec (S Z)` with its
  element type still to come). Every other failure makes the answer
  complete and wrong (red): `Vec Bool (S (S Z))`, `Vec 2 Bool`,
  `Vec (S (S Z)) Bool Bool`, `Boolean`, a bracket too many. The checker has
  no error kinds, so this reads its messages and labels. Otherwise the usual
  `typed_checks` decide red or green.
- **Words** (`Answer::Said`): complete once a word or phrase of either list
  (the right ones or the wrong ones) or a number is in it; then `says`
  decides. This runs on the screen's thread, as it needs no checker.

## Not blocking typing

A type is checked on the worker, as `Request::Live`, carrying the text it is
for. The view sends one at a time: while one is in flight, further edits only
mark the box out of date, and when the answer comes back for text that is no
longer in the box it is dropped and the box's text as it is now is sent. Keys
never wait on the worker.

## Define and fix lessons

Their answer is the exercise cell, checked with `Space L k`, and that does not
change: the lessons' text, course.json and the checks stay as they are. They
get the same box above the prompt, titled `exercise`, with nothing to type in
it: after each load of the notebook (a moment after an edit) the exercise is
checked as `Space L k` checks it, and the box shows neutral while the code
does not check yet or has goals left, red when it checks but fails the
lesson's check, green when it passes (marking the lesson done, as `Space L k`
would). While an edit is unsaved, loading, or its exercise being checked,
the box shows neutral `checking…` rather than its last verdict, which is
about the code before the edit. `Space L k` still shows the whole verdict. This keeps every kind of
lesson live in the same way, for the cost of one check per load.
