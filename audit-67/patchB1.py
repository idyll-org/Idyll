# B1's possible fix in compiler/idyllic-typecheck/src/heads.rs: what is copied counts too
import sys
p=sys.argv[1]+'/compiler/idyllic-typecheck/src/heads.rs'; s=open(p).read()
def sub(a,b):
    global s
    assert s.count(a)==1,(a,s.count(a)); s=s.replace(a,b)
sub("self.put(&on, 0, &|on, by| {\n","let more: usize = alts.iter().map(|a| 1 + splits(&a.body)).sum();\n                self.put(&on, 0, more, &|on, by| {\n")
sub("self.put(&e, 0, &|e, by| Some(Rc::new(Core::Let(","self.put(&e, 0, splits(&body), &|e, by| Some(Rc::new(Core::Let(")
sub("self.put(&f, 0, &|f, by| self.put(&raised(&a, by, 0), 0, &|a, more|","self.put(&f, 0, splits(&a), &|f, by| self.put(&raised(&a, by, 0), 0, 0, &|a, more|")
s=s.replace("self.put(&self.first(e)?, 0, &|e, _|","self.put(&self.first(e)?, 0, 0, &|e, _|")
s=s.replace("c: &Rc<Core>, by: usize, around: &dyn","c: &Rc<Core>, by: usize, copied: usize, around: &dyn")
sub("self.put_in(c, by, around)","self.put_in(c, by, copied, around)")
sub("self.put(e, by, around)","self.put(e, by, copied, around)")
sub("self.put(body, by + 1, around)","self.put(body, by + 1, copied, around)")
sub("self.put(&a.body, by + a.vars.len(), around)","self.put(&a.body, by + a.vars.len(), copied, around)")
sub("checked_sub(alts.len())?","checked_sub(alts.len().saturating_mul(1 + copied))?")
s+='''
/// How many alternatives there are in a term.
fn splits(c: &Rc<Core>) -> usize {
    let found = Cell::new(0);
    c.transform(0, &|c, _| {
        if let Core::Case(_, alts) = &**c {
            found.set(found.get() + alts.len());
        }
        None
    });
    found.get()
}
'''
open(p,'w').write(s)
