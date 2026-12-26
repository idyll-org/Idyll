// The languages the extension serves: Idyll (`.idl`) and literate Idyll
// (`.lidl`, Markdown with Idyll in fenced cells), which the language server
// answers about as it does a `.idl` file. Every command that works on "the
// Idyll file open" asks here.

const IDS = ["idyll", "literate-idyll"];

/// Whether `document` is an Idyll file, literate or not.
function isIdyll(document) {
  return !!document && IDS.includes(document.languageId);
}

module.exports = { IDS, isIdyll };
