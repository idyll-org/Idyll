import os
d='/home/audit67d/perf5/'; os.makedirs(d,exist_ok=True)
P='''trait Sh (a : Type) where
  sh : a -> String
  lst : List a -> String
  lst xs = case xs of { Nil -> ""; x :: r -> sh x ++ lst r }
data Tr a = Lf a | Nd (Tr a) a (Tr a) | Br (List (Tr a))
map : {a b : Type} -> (a -> b) -> List a -> List b
map f Nil = Nil
map f (x :: xs) = f x :: map f xs
concat : List String -> String
concat Nil = ""
concat (x :: xs) = x ++ concat xs
instance Sh a => Sh (List a) where
  sh xs = "[" ++ (case xs of { Nil -> ""; x :: r -> sh x ++ "," ++ sh r }) ++ "]"
instance Sh a => Sh b => Sh (a, b) where
  sh p = "(" ++ (case p of { (x, y) -> sh x ++ "," ++ sh y }) ++ ")"
instance Sh a => Sh (Tr a) where
  sh t = "(" ++ (case t of { Tr.Lf x -> sh x; Tr.Nd l x r -> sh l ++ " " ++ sh x ++ sh r; Tr.Br ks -> sh ks }) ++ ")"
'''
for K in (10,40,120):
    for nm,f in (('tr','(Tr J) (List J)'),('deep','(Tr (List (Tr J))) (List (J, J))')):
        s=P+'data J = Z0 | '+' | '.join('C%d %s J'%(i,f) for i in range(K))+'\ninstance Sh J where\n  sh J.Z0 = "0"\n'
        s+=''.join('  sh (J.C%d a b c) = "%d" ++ sh a ++ sh b ++ sh c\n'%(i,i) for i in range(K)); open(d+'%s%d.idl'%(nm,K),'w').write(s)
        n='fun'+nm
        s=P+'data J = Z0 | '+' | '.join('C%d %s J'%(i,f) for i in range(K))+'\ninstance Sh J where\n  sh j = "<" ++ (case j of { J.Z0 -> "0"; '+'; '.join('J.C%d a b c -> "%d" ++ sh a ++ sh b ++ sh c'%(i,i) for i in range(K))+' }) ++ ">"\n'
        open(d+'%s%d.idl'%(n,K),'w').write(s)
