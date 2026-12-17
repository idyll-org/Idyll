# mira's plugin interface, in Idyll

Bindings for writing [mira](https://github.com/mcdearman/mira) plugins and
scripts in Idyll: a port of mira's Meadow bindings (`bindings/meadow` in mira),
call for call, over `Std.Ffi`. They are kept here until mira has them as
`bindings/idyll`, beside its Meadow and Haskell ones.

A plugin is a library of `@export` functions (see `Std.Ffi` and `@export` in
the tutorial). `src/Mira.idl` is the bindings; `src/Main.idl` is mira's
counter, the plugin mira checks a language's bindings with
(`docs/BINDINGS.md` in mira), which is also the smallest example:

```idyll
@export
mira_plugin_load : (api : Int) -> (app : Int) -> Int32 ! Process
mira_plugin_load api app = M.load api app (\p ->
  let transform = M.lookupComponent p "mira.Transform" in
  ...
  M.addSystem p "step" Stage.Update "counter_step" (Term.Writes transform :: Term.Writes counter :: Nil))

@export
counter_step : (s : Int) -> (user : Int) -> () ! Process
counter_step s user =
  let sys = M.system s user in
  M.forEach2 sys (\e t c -> ...)
```

Built into a library with the Rust compiler (`STEP` replaced by a number):

```sh
idyllic -o libcounter.so bindings/mira
```

The library has what mira looks for: `mira_plugin_abi_version`,
`mira_plugin_load`, the plugin's systems, and the runners the bindings export
with every plugin, `mira_idyll_run` and `mira_idyll_hook` (Meadow's are
`mira_meadow_run` and `mira_meadow_hook`): a dependency's exports are a
plugin's too.

## What is ported

The plugin's life (loading, state kept through reloads, what the systems
keep), components, systems and queries (`forEach0` to `forEach3`, `foldIn`,
several queries), hooks, time, entities, inserting and removing components,
`mira.Transform`, vectors and rotations, logging and the window title.

Handles are typed where Meadow's are numbers: a `Component`, an `Entity`, a
`Stage` and a query's `Term` are their own types, and a position is a `Vec3`.

Not yet: meshes and materials, cameras and lights, models and prefabs,
physics, signals, sound, voxels, input, events, and describing components for
the editor. Each is a call or two over the table, as in the Meadow bindings.

## What mira needs to build Idyll scripts

mira builds a game's Meadow scripts with MeadowBoot. For `.idl` scripts it
would run Idyll's compiler the same way: the script and these bindings as one
package, built into a library with `idyllic -o lib<name>.so <dir>` (or front/'s
`idyll build`, once it builds libraries too), then loaded as any plugin is.
