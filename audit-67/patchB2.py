# B2's and B3's possible fix in trace.rs: what is gone into already is gone into again, from inside itself, only if the whole of its
# case tree chooses, and not only its first `case`; and one that does not start with a `case` not at all
import sys
p=sys.argv[1]+'/compiler/idyllic-typecheck/src/trace.rs'; s=open(p).read()
def sub(a,b):
    global s
    assert s.count(a)==1,(a,s.count(a)); s=s.replace(a,b)
sub("    given_back: usize,\n}\n","    given_back: usize,\n    /// the definitions and methods being gone into here, each inside the one before\n    inside: Vec<(usize, Option<usize>)>,\n}\n")
sub("            given_back: 0,\n","            given_back: 0,\n            inside: Vec::new(),\n")
sub("""chk.unfolds(u, &sp, !self.graph.everywhere) {
                self.steps += 1;
                let v = self.term(&env, &body);
""","""chk.unfolds(u, &sp, !self.graph.everywhere && !self.inside.contains(&(u, None))) {
                self.steps += 1;
                self.inside.push((u, None));
                let v = self.term(&env, &body);
                self.inside.pop();
""")
sub("            if if self.graph.everywhere { chk.decides(&env, body) } else { chk.begins(&env, body) } {\n                self.steps += 1;\n                let r = self.term(&env, body);\n",
"""            let again = self.inside.contains(&(v, Some(field)));
            if if again { starts_with_case(body) && chk.decides(&env, body) } else if self.graph.everywhere { chk.decides(&env, body) } else { chk.begins(&env, body) } {
                self.steps += 1;
                self.inside.push((v, Some(field)));
                let r = self.term(&env, body);
                self.inside.pop();
""")
open(p,'w').write(s)
