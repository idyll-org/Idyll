# The language server: `lsp!`

`lsp!` declares a language server over a compiler's database. Each feature is
a function of the database and a file; the server speaks the protocol and says
it can do exactly what it was given.

```idris
use Lingua (lsp)

lsp! {
  pub Server "miniml" for Session
    | text = setSessionSource
    | diagnostics = diagnosticsOf
    | tree = treeOf
    | hover = hoverAt
    | definition = definitionAt
    | references = referencesAt
    | completion = completionAt
    | symbols = symbolsOf
    | format = formattedOf
    | resolved = resolvedOf
    | requests = serverRequests
}
```

This writes `serveServer ()`, the server on standard input and output until
the editor says `exit`, and, with a `tree`, `tokensServer db file`
(see [highlighting.md](highlighting.md)), and `serveServerInTurn ()`, the same
server over the effect `Lingua.Lsp.Wire`, for a test to tell. `for Session`
means the server makes its database with `newSession ()`. The effects it runs
with are written too: `ServerEffects` (what the features may do), `ServerServing`
(and `Wire`) and `ServerRunning` (and the console). Features that need more
say so after the database, as `mcp!`'s do: `for Session ! { Fs }`.

## Features

Only `text` is required. Files are numbered by the server as they are opened;
places are byte offsets, which is what a compiler counts in. The server
converts to and from the protocol's lines and UTF-16 columns.

| feature        | type                                         | answers                                          |
| -------------- | -------------------------------------------- | ------------------------------------------------ |
| `text`         | `db -> Int -> String -> ()`                  | how an edit reaches the compiler                 |
| `opened`       | `db -> Int -> String -> ()`                  | where a file is, when the editor opens it: its uri |
| `closed`       | `db -> Int -> ()`                            | a file the editor closed, for the language to forget |
| `diagnostics`  | `db -> Int -> Vector Diagnostic`                  | published for every open file after each edit    |
| `tree`         | `db -> Int -> MiniTree`                      | semantic tokens, folding ranges, selection ranges |
| `resolved`     | `db -> Int -> Vector (Int, String)`               | what name resolution says particular tokens are  |
| `hover`        | `db -> Int -> Int -> Maybe (Span, String)`   | hover, as markdown                               |
| `definition`   | `db -> Int -> Int -> Vector (Int, Span)`          | go to definition                                 |
| `references`   | `db -> Int -> Int -> Vector (Int, Span)`          | references, highlights, prepare rename, rename   |
| `completion`   | `db -> Int -> Int -> Vector (String, String)`     | completion: each a label and a detail            |
| `symbols`      | `db -> Int -> Vector (String, String, Span)`      | document symbols: name, kind, place              |
| `format`       | `db -> Int -> String`                        | formatting, as one edit (see [format.md](format.md)) |
| `requests`     | `Vector (String, db -> Asked -> Json)`            | the language's own requests, below               |
| `refuse`       | `db -> Asked -> Maybe (Int, String)`         | a request answered with an error instead, below  |
| `notifications` | `Vector (String, db -> Asked -> Bool)`           | the language's own notifications, below          |
| `capabilities` | `Vector (String, Json)`                           | what else the server says it can do              |

`opened` is called when a file is opened, before its `text`, with the
file's number and its uri. `Lingua.Lsp.pathOf` turns a `file:` uri into the
path on disk, so `file:///c%3A/a%20b.idl` becomes `c:/a b.idl`. Like every
feature, its function can do anything the server can, reading the disk
included. A language that checks a file together with the rest of its
package can use it to find the package's manifest and set the other modules'
texts as inputs. A query can't read the disk, but `opened` can, before
anything is asked.

`closed` is called when the editor closes a file, with the file's number.
The editor is told nothing is wrong in that file any more. A language that
keeps its own copy of each open file's text drops it here, and goes back to
what is on disk. That can change what is wrong in the files still open, so
after `closed` they are all looked at again. On threads, any looking still
under way is stopped first, as for an edit. A server without `closed` only
clears the closed file.

## A language's own requests

`requests` is a list of methods and what answers each. It is for two things:

- **a method of the protocol's that Lingua has no feature for**, such as
  `textDocument/inlayHint`, `textDocument/codeLens`, `workspace/symbol` or
  `completionItem/resolve`;
- **a method only this language has**, such as a request for a definition's
  intermediate code.

```idris
serverRequests : Vector (String, SessionDb -> Asked -> Json ! ServerEffects)
serverRequests = V.fromList #[("miniml/type", typeRequest), ("textDocument/inlayHint", hintsOf)]

typeRequest : (db : [] SessionDb) -> (a : [] Asked) -> Json ! ServerEffects
typeRequest db a = J.jString (typeIn db (askedFile a))

hintsOf : (db : [] SessionDb) -> (a : [] Asked) -> Json ! ServerEffects
hintsOf db a =
  let
    t = typeIn db (askedFile a)
  in if S.isEmpty t then J.jArray V.empty
    else J.jArray (V.singleton (J.jObject (V.fromList #[
      ("position", positionIn a (S.byteLength (S.trimEnd (askedText a)))),
      ("label", J.jString (": " ++ t)),
      ("paddingLeft", J.jBool True)])))
```

(A list of functions is typed with the full effect row on each, and each
function's parameters `[]`: a function whose row is smaller, or whose
signature names no grades, does not fit into a vector of the others.)

An answer is a function of the database and what was asked,
`Lingua.Lsp.Asked`, and is the request's result as JSON (`Std.Json`). What
was asked is read through its readers:

| reader          | answers                                                        |
| --------------- | -------------------------------------------------------------- |
| `askedMethod a` | the method                                                     |
| `askedFile a`   | the file its `textDocument` names, or `-1`                     |
| `askedText a`   | that file's text                                               |
| `askedOffset a` | the byte its `position` is at, or `0` if it has none           |
| `askedParams a` | its parameters, as they came                                   |
| `askedDocs a`   | the documents open: `uriOf`, `textOf`, `fileOf`, `openFiles`   |

For writing the answer in the protocol's terms:

| function                    | answers                                                    |
| --------------------------- | ---------------------------------------------------------- |
| `rangeIn a span`            | a `Span` of the file asked about, as a range               |
| `positionIn a offset`       | a byte of it, as a position                                |
| `locationIn a (file, span)` | a place in any open file, as a location                    |
| `byteIn a (V.fromList #["range", "start"])` | the byte a position among the parameters is at |

Rules:

- **The language's answer comes first.** A request given for a method Lingua
  does answer, `textDocument/completion` say, is asked in Lingua's place.
- **A request about no open file** is asked only if the method is one of the
  language's own, with `file = -1` and an empty text. `workspace/symbol` is
  such a request.
- **The server says it can.** For `textDocument/inlayHint`,
  `textDocument/codeLens` (with `codeLens/resolve`), `workspace/symbol` and
  `completionItem/resolve` the capability is written for you. For any other
  method of the protocol's that an editor must be told of, give it in
  `capabilities`; of two that say the same thing, yours is the one sent.
- A method of the language's own needs no capability. The editor's extension
  sends it.
- **A method nobody answers** gets the error `-32601` with the message
  `unhandled request: <method>`, whether or not the file it names is open.
  A method Lingua answers, asked about a file that isn't open, gets `null`.

## Refusing a request

`refuse` is asked about every request before anything answers it, Lingua's
own included. Return `Just (code, message)` to answer with that error
instead, or `Nothing` to let the request be answered as usual.

```idris
refusalOf : (db : [] SessionDb) -> (a : [] Asked) -> Maybe (Int, String) ! ServerEffects
refusalOf db a =
  if askedMethod a != "textDocument/rename" then Nothing
  else let
    name = newName (askedParams a)
  in if isName name then Nothing else Just (requestFailed, "`" ++ name ++ "` is not a name")
```

`Lingua.Lsp` names the codes: `requestFailed` (`-32803`), `invalidParams`
(`-32602`), `methodNotFound` (`-32601`), `invalidRequest` (`-32600`) and
`serverNotInitialized` (`-32002`). A refusal keeps Lingua's own answer for
every other case, so a language that can't rename a module refuses that one
rename and still has Lingua rename everything else.

## A language's own notifications

The server handles `initialized`, `exit` and the document notifications
itself. `notifications` gives what the language does when it hears any other
notification, such as `workspace/didChangeWatchedFiles`. Each is asked with
the notification as an `Asked`, its file `-1` unless the notification names an
open document. It returns whether what is wrong in the open files may have
changed. On `True`, every open file is looked at again and its diagnostics
published.

```idris
serverNotifications : Vector (String, SessionDb -> Asked -> Bool ! ServerEffects)
serverNotifications = V.singleton ("workspace/didChangeWatchedFiles", restudied)

restudied : (db : [] SessionDb) -> (a : [] Asked) -> Bool ! ServerEffects
restudied db a = …
```

A threaded server stops any looking under way before the language hears a
notification, since what it does may set an input. Whatever the looking hadn't
finished is looked at again, even when the language returns `False`.

Any other notification is ignored.

## The session

The server follows the protocol's lifecycle:

- **Before the editor says `initialized`**, every request except `initialize`
  is answered `serverNotInitialized`.
- **After `shutdown`**, every request is answered `invalidRequest` with the
  message `the server is shutting down`. `exit` ends the server.
- **Closing a document forgets it.** The server publishes an empty list of
  diagnostics for it, since nothing will update them now. After that it
  isn't looked at after edits, and a request about it is asked as about a file
  that isn't open. Opened again, it keeps its number, and `opened` is told
  again.

`initialize` is answered with the capabilities alone. The server doesn't
write `positionEncoding` (UTF-16 is what the protocol assumes) or
`serverInfo`.

## Testing a server

`Lingua.Lsp.told messages server` runs a server against the messages an editor
would send, and answers what it wrote, each message as JSON:

```idris
@test
theServerAnswersARequestOfTheLanguagesOwn : () -> () ! {Test, Thread, Mut, Div}
theServerAnswersARequestOfTheLanguagesOwn u =
  let
    said = told (V.fromList #[opening "file:///a.txt" "hello", asking 1 "session/size" (inFile "file:///a.txt")]) serveServerInTurn
  in assertEq (M.andThen (J.get "result") (V.get said 1)) (Just (J.jInt 5)) "what the file is, from the session an edit set the text of"
```

The first thing written after an edit is the diagnostics of every open file,
so a request's reply comes after those.

`told` begins the session as an editor does. If `messages` have no
`initialize`, it sends `initialize` and `initialized` first, and leaves its
own `initialize`'s reply out of what it returns. If they have `initialize` but
no `initialized`, it sends `initialized` right after. To send exactly the
messages given, as a test of the lifecycle must, use `toldAsSent`.
[examples/Session](../examples/Session/src/Server.idl) has the helpers
`opening`, `asking` and `inFile`, and six tests of a server over a word tree.

## On threads

By default a server does one thing at a time: a message is read when the one
before it has been answered, and each edit publishes the diagnostics of every
open file before the next message is looked at. A request waits behind that.

`threaded`, after the database's name, makes it a server on three threads:

```idris
lsp! {
  pub Server "miniml" for Session threaded
    | text = setSessionSource
    …
}
```

| thread            | does                                                          |
| ----------------- | ------------------------------------------------------------- |
| one that reads    | reads each message as it comes, so the editor is never kept waiting to be read |
| one that looks    | runs `diagnostics` over every open file after an edit         |
| one that answers  | keeps the open documents, answers requests, and is the only one that writes |

What this changes:

- **A request is answered while the files are still being looked at.**
  Formatting a file needs only its tree, and no longer waits for it to be
  checked. A request that needs what the other thread is working out waits
  for that query and no longer.
- **An edit stops the looking.** The answering thread interrupts the database
  (`interrupt<Db>`, see [drivers.md](drivers.md#stopping-work-under-way)),
  waits for the thread to end, sets the text and starts again. So a burst of
  edits publishes diagnostics once, for the text that is there at the end.
  Twenty edits sent together publish once.
- **What was found for a text that has gone is not sent.**

What it asks of the language:

- **`diagnostics` must answer and not raise.** It runs on a thread of its
  own, and a query stopped under it raises `QueryError.Interrupted`. Catch
  it and answer nothing, with `Std.Exn.toResult`; what it
  answers then is thrown away. A thread starts with no handlers
  (`Std.Thread`), so there is nothing on it to catch what `diagnostics` lets
  out.
- Every other feature runs on the answering thread, as before.

Every server also writes `serve<Name>InTurn ()`, the same server one thing
at a time over `Wire`. It is what a test tells with `told`, since a thread that
reads does not read what a test supplies. On standard input, a message's
header is read a line at a time and its body by its `Content-Length`, with
the console's `readExact`.

Leave `threaded` out for a server whose language checks a file faster than
anyone types.

## Limits

- **Requests are answered one at a time.** On threads, a request that takes
  long keeps the next request waiting, though not the reading of edits.
- **Whole documents.** The server asks the editor for a file's whole text on
  each change.
- **A request is not cancelled.** `$/cancelRequest` is ignored; only looking
  for what is wrong is stopped, and by an edit.
- **Semantic tokens have classes and no modifiers.**
- **The server sends nothing but replies and diagnostics.** A language's
  request cannot make the server ask the editor for something.
