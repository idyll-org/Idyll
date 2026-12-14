exec(open('/home/audit67c/patch.py').read().split("sub('calls.rs'")[0])
sub('termination.rs',[
("        self.decides(&env, &f.body).then(|| (env, f.body.clone(), f.arity))","        self.begins(&env, &f.body).then(|| (env, f.body.clone(), f.arity))"),
("    /// Whether a case tree chooses its way down to a right-hand side.","""    /// Whether a case tree chooses where it starts, if it starts with a `case`.
    pub(super) fn begins(&self, env: &Env, c: &Core) -> bool {
        match c {
            Core::Runtime(_, inner) => self.begins(env, inner),
            Core::Let(_, e, body) => self.begins(&env.push(self.eval(env, e)), body),
            Core::Case(scrutinee, alts) => {
                let v = self.force(self.eval(env, scrutinee));
                self.choose(&v, alts).is_some()
            }
            _ => true,
        }
    }

    /// Whether a case tree chooses its way down to a right-hand side."""),
])
sub('trace.rs',[("if chk.decides(&env, body) {","if chk.begins(&env, body) {")])
