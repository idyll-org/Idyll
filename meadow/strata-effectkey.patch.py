f='D:/idyll-notes/strata-patch/Strata/src/Eval.mw'
raw=open(f,encoding='utf8',newline='').read(); s=raw.replace('\r\n','\n')
i=s.index('-- A printed form of an effect, the same for two only if'); j=s.index('fun padded (n : Int) : String =',i)
s=s[:i]+'''-- A printed form of an effect, the same for two only if they are the same,
-- every solved metavariable in it expanded. What has a term of its own in it, a
-- function's type or a `case` that waits, says what that comes to, on variables
-- of its own that are past every level there is.
@pub fun effectKey (tc : Tc s f p) (v : Value) : String ! { St s | e } = keyUnder tc v 0

fun keyUnder (tc : Tc s f p) (v : Value) (n : Int) : String ! { St s | e } =
  let of = \\a -> keyUnder tc a n in
  let under = \\env vars body -> keyUnder tc (eval tc (V.foldl (\\acc i -> Va.push acc (Va.vvar (pastAll () + n + i) "x")) env (V.range 0 vars)) body) (n + vars) in
  let spine =
    \\sp ->
      S.join
        ""
        (V.map
           (\\e ->
             match e with
             | Elim.App a -> " (" ++ of a ++ ")"
             | Elim.Unbox -> " Unbox"
             | Elim.Case env alts ->
                 " Case {"
                   ++ S.join "; " (V.map (\\a -> match a with | CaseAlt.CaseAlt h _ vars body -> headKey h ++ ": " ++ under env (V.len vars) body) alts)
                   ++ "}"
             | Elim.Splice -> " Splice")
           sp)
  in
  match force tc v with
  | Value.Rigid l _ sp -> "v" ++ padded l ++ spine sp
  | Value.Flex m sp -> "?" ++ padded m ++ spine sp
  | Value.Opaque u _ sp -> "c" ++ padded u ++ spine sp
  | Value.Stuck h sp -> "(" ++ of h ++ ")" ++ spine sp
  | Value.Lam _ (Closure.Closure env body) -> "\\\\" ++ under env 1 body
  | Value.Pi _ icit g r dom (Closure.Closure env body) ->
      let how = match icit with | Icit.Explicit -> "explicit" | Icit.Implicit -> "implicit" | Icit.Auto -> "auto" in
      "(${how} [${of g}, ${of r}] ${of dom} -> ${under env 1 body})"
  | Value.BoxIntro a -> "[" ++ of a ++ "]"
  | Value.BoxTy g a -> of a ++ " [" ++ of g ++ "]"
  | Value.Comp t e -> "(" ++ of t ++ " ! " ++ of e ++ ")"
  | Value.Code a -> "(Code " ++ of a ++ ")"
  | Value.Quote a -> "quote{" ++ of a ++ "}"
  | Value.Prim p args -> C.primName p ++ S.join "" (V.map (\\a -> " (" ++ of a ++ ")") args)
  | Value.Row (Row.Row ls ts) -> "{" ++ S.join "," (V.map (\\kv -> of (snd kv)) (V.append ls ts)) ++ "}"
  | Value.Handle env c -> "handle{" ++ C.shown False (quote tc (pastAll () + n) (Value.Handle env c)) ++ "}"
  | fv -> Va.atomKey fv

-- (more variables than are ever in scope)
fun pastAll () : Int = 1099511627776

fun headKey (h : Head) : String = match h with | Head.Con u -> show u | Head.BoolLit b -> if b then "True" else "False"

'''+s[j:]
open(f,'w',encoding='utf8',newline='').write(s.replace('\n','\r\n') if '\r\n' in raw else s)
