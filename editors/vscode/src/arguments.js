// How the arguments typed for "Debug Function" are read: one line, split
// into the arguments it holds. Kept apart from `debug.js` because that file
// cannot be loaded outside VS Code (it requires the `vscode` module), and
// this is the part worth testing.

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

module.exports = { splitArguments };
