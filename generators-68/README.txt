To fix once #66 is merged (all on master too, found by its audits)
1  checker-memory.idl  the Rust compiler's memory grows without end (3 GB in 6 s). Run it only with a memory limit, on the cloud.
2  narrowed-effect.idl  an effect whose type a match narrows is refused (both compilers); Rust's debug build sometimes
   panics writing the message (eval.rs:262, subtract with overflow).
3  ap (RP RI RS) f = f (1, "x"): a nested pattern's knowledge is lost.
4  Rust refuses an effect at a function type ("has the effects Exn (Int -> Int), but its type allows Exn (Int -> Int)"):
   D:\idyll-notes\audit66i\findings\C2*. front/ takes it.
5  Linux releases need glibc 2.39 (waits for Meadow's).

DONE 2026-12-13, pull request #68 (branch after-66, 5 commits on 39d7f437). What this folder has:
  gen9.py                  the new generator (BAD=.3 throws some effects of the wrong type); nk.sh, run.sh, det.sh, tm5.sh, mk5.py: how it was run
  keep.tgz                 results
  res.py                   how the conflicts with #67 (71b9bd97) are settled; done in D:\idyll-after-66-merge, branch after-66-with-67 (local)
  merged-with-67-suite.txt the compiler's tests, front/ compared, on that merge
  meadow-tuple-in-vector-pattern.mw   a bug in Meadow found on the way: `| [(e, w)] -> ..` builds Cut that does not bind
