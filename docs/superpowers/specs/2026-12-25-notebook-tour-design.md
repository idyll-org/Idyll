# The tour in the notebook

Asked by Chris on 2026-12-25: "the :learn is nice using ratatui and colors,
but the :tour isn't. Make the tour like the learning section. Use ratatui,
color the code with semantic highlighting. And have the same box for
inputting code to try it out at the bottom."

## Form

The steps stay in `tour.rs` (moved into the library, so that the line REPL
and the notebook share them): one source, which its tests already replay.
The notebook's tour is made from them: a notebook a section (six), each
step a `##` heading, its text as prose, and its examples as cells:

- an example that declares something is a code cell (```` ```idyll ````),
  so the checker colours, checks and underlines it as any cell, and the
  try box and the prompt see what it declares;
- an expression is an `eval` cell, run with `Space r` (or `Space R`);
- an example the checker turns down is an `eval` cell too, after a line
  saying what it is turned down with, so that running it shows the error.

A section's notebook is written into `Tour` in the notebooks folder the
first time it is opened, as a lesson is into `Learn`, and is yours from
then on. A few steps whose words are about the line REPL (Enter and empty
lines, `:reset`, the continuation prompt) say it the notebook's way there.

## Keys

`Space T` is the tour's menu, as `Space L` is the lesson's: `Space T n`
and `Space T p` go to the next and the last step (the cursor to its heading,
at the top of the screen; past a section's end, the next section's
notebook; a step whose heading is not in the reader's copy is gone past),
`Space T t` puts the step's next one-line example in the try box, as the
line REPL's `:try` puts it on the prompt, and `Space T c` lists the
sections. It offers only examples in `eval` cells (a declaration is in a
code cell already, and tried again would declare it over), and none that
uses a name only an `eval` cell declares (the `@linear` declaration of
`app`), since the try box does not see `eval` cells: for those the step
says to run them in their cells. At the prompt `:next`, `:back`, `:try` and `:tour N` or
`:tour SECTION` do the same. The header says `tour · step N of M`, for the
step the cursor is in.

## The try box

A box above the prompt, titled `try`, as the lessons' answer box is: `Tab`
from the document goes to it, `Tab` in it to the prompt, `Esc` back to the
document. As it is typed, the worker is asked its type at once, one
question at a time, an answer about text since typed over dropped and the
box's text then asked (and asked again when the notebook is read again): the title shows `: T` while it checks, and nothing while it
does not (yet); the border stays neutral. The answer brings the box's
tokens too, so what is typed is coloured as a cell is (what the text still
begins with keeps its colours until the next answer). `Enter` runs it, as the prompt
runs an entry, in the prompt's session (the section's code, and what was
tried before): the border turns green when it ran, red when it did not,
with the first line of why in the title, and what it came to is shown
above the box, as an entry's is. The text stays, to change and run again;
`↑` `↓` go through what was tried. Running only on `Enter` keeps code with
effects (`putStrLn`, `intBetween`) from running at every key. Keys never
wait on the worker. The worker cannot be interrupted yet, so while a try
runs the title says that `Esc` leaves the box and that a loop cannot be
stopped yet.

## The line REPL

`idyll --plain` and the line REPL's `:tour`, `:next`, `:back` and `:try`
are as they were. The start screen's **The tour** and `:tour` at its
prompt open the notebook's tour instead of the line REPL.
