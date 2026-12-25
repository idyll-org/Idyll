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

The box's state is also said in words in its title (`✓ right`, `✗ …`), so
that `--plain` shows it without colour.

## Keys

- `Tab` from the document goes to the box in a predict lesson (elsewhere it
  still goes to the prompt); `Tab` in the box goes on to the prompt.
- `Space L a` goes to the box from the document or the tree.
- `Esc` and `Enter` in the box go back to the document. Nothing needs
  entering: the answer is checked as it is typed.
- `:` from the document still goes to the prompt, and `:answer TEXT` still
  works there, for those used to it; the lessons and docs point to the box.

## When an answer is complete

- **A type** (`Answer::Typed`): the worker first declares
  `check0 : (A) -> (A)` with `check0 x = x`. If that fails (the text does not
  parse, names something not in scope yet, such as `Ve` on the way to `Vec`,
  or is not a type, such as `Vec (S Z)` with its element type still to come),
  or leaves a goal, the answer is not complete and the box stays neutral,
  with the checker's reason dim in its title. Otherwise the usual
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
would). `Space L k` still shows the whole verdict. This keeps every kind of
lesson live in the same way, for the cost of one check per load.
