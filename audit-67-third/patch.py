import sys
T='/home/audit67c/wt/compiler/idyllic-typecheck/src/'
def sub(f,ps):
    s=open(T+f).read()
    for a,b in ps:
        assert s.count(a)==1,(f,s.count(a),a[:60]); s=s.replace(a,b)
    open(T+f,'w').write(s)
sub('calls.rs',[
("let is = |n: &Node| {\n            n.what == what\n","let is = |n: &Node| {\n            n.what == what\n                && (what != What::Function || n.takes >= given_to)\n"),
("fn node(&mut self, what: What, known: Vec<(usize, Shape)>, facts: Vec<Fact>) -> Option<usize> {","fn node(&mut self, what: What, known: Vec<(usize, Shape)>, facts: Vec<Fact>, given_to: usize) -> Option<usize> {"),
("(1 + 1 + arity(&cl.body), false)","((1 + 1 + arity(&cl.body)).max(given_to), false)"),
("self.node(What::Of(*u, None), Vec::new(), Vec::new());","self.node(What::Of(*u, None), Vec::new(), Vec::new(), 0);"),
("self.node(What::Making(*u), Vec::new(), Vec::new());","self.node(What::Making(*u), Vec::new(), Vec::new(), 0);"),
("self.node(What::Of(*u, Some(i)), Vec::new(), Vec::new());","self.node(What::Of(*u, Some(i)), Vec::new(), Vec::new(), 0);"),
("let node = self.node(what, known, facts)?;","let node = self.node(what, known, facts, args.len())?;"),
])
sub('trace.rs',[
("    kept: Option<Lvl>,\n","    kept: Option<Lvl>,\n    /// whether what is gone through next is all that the node does\n    at_head: bool,\n"),
("            kept: None,\n            steps: 0,","            kept: None,\n            at_head: false,\n            steps: 0,"),
("        let v = self.term(env, body);\n        let v = self.give(v, more.to_vec());","        self.at_head = true;\n        let v = self.term(env, body);\n        self.at_head = false;\n        let v = self.give(v, more.to_vec());"),
("        let chk = self.graph.chk;\n        match &**c {\n            Core::Runtime(_, inner) => self.term(env, inner),\n            Core::Opaque(u, x) => self.reach(*u, x, Vec::new(), None),","        let chk = self.graph.chk;\n        let at_head = std::mem::replace(&mut self.at_head, false);\n        match &**c {\n            Core::Runtime(_, inner) => {\n                self.at_head = at_head;\n                self.term(env, inner)\n            }\n            Core::Opaque(u, x) => self.reach(*u, x, Vec::new(), None),"),
("                let v = self.term(env, e);\n                self.term(&env.push(v), body)","                let v = self.term(env, e);\n                self.at_head = at_head;\n                self.term(&env.push(v), body)"),
("                let v = self.term(env, scrutinee);\n                self.case(v, env, alts)","                let v = self.term(env, scrutinee);\n                self.case(v, env, alts, at_head)"),
("    fn case(&mut self, v: Rc<Value>, env: &Env, alts: &Rc<Vec<CaseAlt>>) -> Rc<Value> {","    fn case(&mut self, v: Rc<Value>, env: &Env, alts: &Rc<Vec<CaseAlt>>, at_head: bool) -> Rc<Value> {"),
("            let env = fields.into_iter().fold(env.clone(), |env, f| env.push(f));\n            return self.term(&env, &alt.body);","            let env = fields.into_iter().fold(env.clone(), |env, f| env.push(f));\n            self.at_head = at_head;\n            return self.term(&env, &alt.body);"),
("            concerned |= self.alternative(&v, env, alt, |w, env| {\n                let r = w.term(env, &alt.body);","            self.at_head = at_head;\n            concerned |= self.alternative(&v, env, alt, |w, env| {\n                w.at_head = at_head;\n                let r = w.term(env, &alt.body);"),
("        let lvl = self.lvl();\n        let n = alt.vars.len();\n        let whole = self.origin_of(v);","        let lvl = self.lvl();\n        let n = alt.vars.len();\n        // (one that waits in a normal form is there with nothing known of it)\n        if self.graph.everywhere && !std::mem::replace(&mut self.at_head, false) {\n            let env = alt.vars.iter().enumerate().fold(env.clone(), |env, (i, x)| env.push(vvar(lvl + i, x.clone())));\n            let kept = self.kept;\n            self.kept = kept.or(Some(lvl));\n            let facts = std::mem::take(&mut self.facts);\n            let out = self.under(n, None, |w| each(w, &env));\n            self.facts = facts;\n            self.kept = kept;\n            return out;\n        }\n        let whole = self.origin_of(v);"),
])
