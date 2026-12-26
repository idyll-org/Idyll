# mira's plugin interface, in Idyll

Bindings for writing [mira](https://github.com/mcdearman/mira) plugins and
scripts in Idyll, over `Std.Ffi`: each call is one slot of mira's table of
the engine's functions. They are kept here until mira has them as
`bindings/idyll`, beside its other languages' bindings.

A plugin is a library of `@export` functions (see `Std.Ffi` and `@export` in
the tutorial). `src/Mira.idl` is the bindings; `src/Main.idl` is mira's
counter, the plugin mira checks a language's bindings with
(`docs/BINDINGS.md` in mira), which is also the smallest example:

```idris
@export
mira_plugin_load : Int -> Int -> Int32 ! Process
mira_plugin_load api app =
  M.load api app (\p ->
    let transform = M.lookupComponent p "mira.Transform"
        counter = M.registerComponent p "test.Counter" 4 4
        ...
        stepping =
          M.addSystem p "step" Stage.Update "counter_step" (Term.Writes transform :: Term.Writes counter :: Nil)
    in ...)

@export
counter_step : Int -> Int -> () ! Process
counter_step s user =
  let sys = M.system s user
      ...
  in M.forEach2 sys (\e t c -> ...)
```

Built into a library with the Rust compiler (`STEP` replaced by a number):

```sh
idyllic -o libcounter.so bindings/MiraCounter
```

`idyll build --release --target <triple>` builds the same library, in the
package's `target/release/<triple>/`.

The library has what mira looks for: `mira_plugin_abi_version`,
`mira_plugin_load`, the plugin's systems, and the runners the bindings export
with every plugin, `mira_idyll_run` and `mira_idyll_hook`: a dependency's
exports are a plugin's too.

## What is ported

The plugin's life (loading, state kept through reloads, what the systems
keep), components, systems and queries (`forEach0` to `forEach3`, `foldIn`,
several queries), hooks, time, entities, inserting and removing components,
`mira.Transform`, vectors and rotations, logging and the window title.

Handles are typed rather than bare numbers: a `Component`, an `Entity`, a
`Stage` and a query's `Term` are their own types, and a position is a `Vec3`.

Not yet: meshes and materials, cameras and lights, models and prefabs,
physics, signals, sound, voxels, input, events, and describing components for
the editor. Each is a call or two over the table.

## What mira needs to build Idyll scripts

mira does not build `.idl` scripts yet. To build one it would run Idyll's
compiler on the script and these bindings as one package, built into a
library with `idyllic -o lib<name>.so <dir>`, then loaded as any plugin is.
