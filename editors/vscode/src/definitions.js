// What the "Debug" lens needs to know of a file and of what is typed for it,
// read from the text alone: the top-level functions, each with its signature
// and its parameters, and arguments split one from the next.
//
// Kept apart from `debug.js` because that file cannot be loaded outside VS
// Code (it requires the `vscode` module), and this is the part worth testing.
// It reads as little as it can: a function is a top-level name given a type
// with an arrow in it (`double : Int -> Int`), and the debugger itself says
// what is wrong with anything else.

/// Words that start a top-level declaration that is not a definition.
const KEYWORDS = new Set([
  "data", "type", "effect", "use", "module", "trait", "instance", "handler",
  "native", "codata", "record", "let", "in", "if", "then", "else", "case",
  "of", "match", "with", "where", "infix", "infixl", "infixr", "import",
]);

/// `text` with what a comment says blanked out, line for line: `--` to the
/// end of a line, and `{- .. -}` (nested), so that a signature in a comment
/// is not one. Strings are kept as they are.
function uncommented(text) {
  let out = "";
  let depth = 0;
  let inString = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    const next = text[i + 1];
    if (depth > 0) {
      if (c === "{" && next === "-") {
        depth++;
        out += "  ";
        i++;
      } else if (c === "-" && next === "}") {
        depth--;
        out += "  ";
        i++;
      } else {
        out += c === "\n" ? "\n" : " ";
      }
      continue;
    }
    if (inString) {
      out += c;
      if (c === "\\" && next !== undefined) {
        out += next;
        i++;
      } else if (c === '"' || c === "\n") {
        inString = false;
      }
      continue;
    }
    if (c === '"') {
      inString = true;
      out += c;
    } else if (c === "{" && next === "-") {
      depth = 1;
      out += "  ";
      i++;
    } else if (c === "-" && next === "-") {
      while (i < text.length && text[i] !== "\n") {
        out += " ";
        i++;
      }
      if (i < text.length) out += "\n";
    } else {
      out += c;
    }
  }
  return out;
}

/// `s` split at each `sep` that is not inside brackets of any kind.
function splitTop(s, sep) {
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if ("([{".includes(c)) depth++;
    else if (")]}".includes(c)) depth--;
    else if (depth === 0 && s.startsWith(sep, i)) {
      parts.push(s.slice(start, i));
      start = i + sep.length;
      i += sep.length - 1;
    }
  }
  parts.push(s.slice(start));
  return parts.map((p) => p.trim());
}

/// The parameters a signature says a function takes, each as its name where
/// it has one (`(x : Int)`) or its type: implicit ones (`{a : Type}`) and
/// constraints (`Add a =>`) left out, which the caller does not give.
function parameters(signature) {
  // (what it may perform is after the last arrow, and is no parameter)
  const parts = splitTop(signature, "->");
  const params = [];
  for (let part of parts.slice(0, -1)) {
    // `Add a => (r : Ref a)` is the parameter `r`
    const constrained = splitTop(part, "=>");
    part = constrained[constrained.length - 1];
    if (!part || part.startsWith("{")) continue;
    const named = /^\(\s*([a-z_][A-Za-z0-9_']*)\s*:/.exec(part);
    params.push(named ? named[1] : part);
  }
  return params;
}

/// The top-level functions of a file: each with its name, the line (from 0)
/// its signature is on, its signature, and its parameters.
function definitions(text) {
  const lines = uncommented(text).split("\n");
  const out = [];
  for (let i = 0; i < lines.length; i++) {
    const m = /^([a-z_][A-Za-z0-9_']*)\s*:(?!:)\s*(.*)$/.exec(lines[i]);
    if (!m || KEYWORDS.has(m[1])) continue;
    // a signature goes on over the lines after it that are indented
    let signature = m[2];
    for (let j = i + 1; j < lines.length && /^\s+\S/.test(lines[j]); j++) {
      signature += " " + lines[j].trim();
    }
    signature = signature.trim();
    if (splitTop(signature, "->").length < 2) continue;
    out.push({ name: m[1], line: i, signature, params: parameters(signature) });
  }
  return out;
}

/// Arguments typed in one line, each written as Idyll writes an expression,
/// split at the spaces between them: a string, a character, and what is in
/// brackets is one argument however many spaces it has. `21 "a b" (Just 1)`
/// is three.
function splitArguments(typed) {
  const args = [];
  let current = "";
  let depth = 0;
  let quote = null;
  for (let i = 0; i < typed.length; i++) {
    const c = typed[i];
    if (quote) {
      current += c;
      if (c === "\\" && i + 1 < typed.length) {
        current += typed[++i];
      } else if (c === quote) {
        quote = null;
      }
      continue;
    }
    if (c === '"' || (c === "'" && /^'(\\.|[^'\\])'/.test(typed.slice(i)))) {
      quote = c;
      current += c;
    } else if ("([{".includes(c)) {
      depth++;
      current += c;
    } else if (")]}".includes(c)) {
      depth--;
      current += c;
    } else if (/\s/.test(c) && depth === 0) {
      if (current) args.push(current);
      current = "";
    } else {
      current += c;
    }
  }
  if (current) args.push(current);
  return args;
}

module.exports = { definitions, parameters, splitArguments, uncommented };
