#!/bin/sh
# Builds Idyll from source and installs it, on macOS, Linux and Windows (from
# Git Bash).
#
#   scripts/install.sh
#
# Released builds are installed with idyllup (`idyllup install`); this
# builds the toolchain from source and puts it on your PATH. It needs a Rust
# toolchain.
#
# Two binaries are built, and installed in ~/.idyll/bin:
#
#   idyll        the driver (idyll-driver/): the REPL, the build system,
#                the formatter
#   idyllic      the compiler (compiler/), which checks a single file
#
# Beside them go Idyll's runtimes, which run its programs: `glade` (the
# bytecode VM, https://github.com/idyll-org/Glade) and `silo` (native code
# through LLVM, https://github.com/idyll-org/Silo). Each is downloaded, built
# already, from its repository's nightly release for this system (its edge
# release when there is no nightly yet), or built with cargo where there is no
# release for this system. Silo links with clang, which it looks for on PATH.
# `--runtimes-only` installs just these two; `--no-runtimes` leaves them out.
# A download is checked against the release's SHA256SUMS where it has one
# (IDYLL_REQUIRE_CHECKSUMS=1: and refused where it has none). Only a release
# that has no build for this system -- not a download that failed -- is built
# with cargo instead, from the runtime's repository (IDYLL_NO_BUILD_FALLBACK=1:
# never, as CI's release builds ask).
#
# Installs before this one also had `idyll-rust` and `idyll-front`, from when
# the shipped `idyll` was front/, an earlier compiler; they are
# removed.
#
# The source is the checkout this script is in, when it is in one. Otherwise --
# piped from curl, or asked for a `--version` -- it is cloned into
# ~/.idyll/src, and that is all that is downloaded. `--local <path>` builds a
# checkout somewhere else.
#
# The PATH is edited as idyllup edits it: a file, ~/.idyll/env,
# adds the bin directory, and each shell profile that exists gets one line that
# sources it, under a marker comment, so a rerun finds the line and leaves it.
# On Windows the directory is also added to the user PATH in the registry, which
# is what a terminal other than Git Bash reads. `--uninstall` undoes both.
#
# Working on Idyll itself? `--with-extension` builds and installs the VS Code
# extension alongside it.
#
# Run with --help for the options.

set -eu

REPO="idyll-org/Idyll"
IDYLL_HOME="${IDYLL_HOME:-$HOME/.idyll}"

VERSION="latest"
LOCAL=""
UNINSTALL=0
EXTENSION=0
MODIFY_PATH=1
RUNTIMES=1
RUNTIMES_ONLY=0
# The release of each runtime to fetch: `nightly`, `edge`, or a tag.
RUNTIME_RELEASE="${IDYLL_RUNTIME_RELEASE:-nightly}"

# What a profile carries above the line that sources the env file. The line
# itself, which names the env file, is what a rerun and the removal look for.
MARK="# added by the idyll installer"

main() {
    parse_args "$@"

    # Everything below names files under IDYLL_HOME, some of them in files that
    # outlive this run (the profiles, the registry), so the path must be whole.
    if [ "$UNINSTALL" -eq 1 ]; then
        [ -d "$IDYLL_HOME" ] || err "idyll is not installed at $IDYLL_HOME"
    fi
    mkdir -p "$IDYLL_HOME"
    IDYLL_HOME="$(cd "$IDYLL_HOME" && pwd)"
    BIN_DIR="$IDYLL_HOME/bin"
    ENV_FILE="$IDYLL_HOME/env"

    # Uninstalling builds nothing, so it needs nothing but this script.
    if [ "$UNINSTALL" -eq 1 ]; then
        uninstall
        exit 0
    fi

    if [ "$RUNTIMES_ONLY" -eq 1 ]; then
        mkdir -p "$BIN_DIR"
        install_runtimes
        exit 0
    fi

    build_everything
}

# --- argument parsing -------------------------------------------------------

parse_args() {
    while [ $# -gt 0 ]; do
        case "$1" in
            --version)
                [ $# -ge 2 ] || err "--version needs a tag, e.g. --version v0.1.0-alpha"
                VERSION="$2"
                shift 2
                ;;
            --local)
                [ $# -ge 2 ] || err "--local needs the path to an idyll checkout"
                LOCAL="$2"
                shift 2
                ;;
            --with-extension) EXTENSION=1; shift ;;
            --no-modify-path) MODIFY_PATH=0; shift ;;
            --no-runtimes) RUNTIMES=0; shift ;;
            --runtimes-only) RUNTIMES_ONLY=1; MODIFY_PATH=0; shift ;;
            --uninstall) UNINSTALL=1; shift ;;
            --help|-h) usage; exit 0 ;;
            *) err "unknown option: $1 (try --help)" ;;
        esac
    done
}

usage() {
    cat <<'EOF'
Builds the Idyll toolchain from source and installs it.

    scripts/install.sh [options]

    --version <TAG>    fetch and build that tag, rather than this checkout
    --local <PATH>     build the checkout at PATH, rather than this one
    --with-extension   also build and install the VS Code extension
    --no-modify-path   do not touch your shell profiles or PATH
    --no-runtimes      do not install the runtimes, glade and silo
    --runtimes-only    install only the runtimes, glade and silo
    --uninstall        remove Idyll's binaries and undo the PATH entry

Two binaries are built and installed in ~/.idyll/bin:

    idyll          the REPL, the build system and the formatter
    idyllic        the compiler, on a single file

Beside them go Idyll's runtimes, `glade` and `silo`, downloaded from their
nightly releases (IDYLL_RUNTIME_RELEASE names another: edge, or a tag;
IDYLL_GLADE_RELEASE and IDYLL_SILO_RELEASE name one for each), or built with
cargo where none is built for this system. Silo links with clang.
A download is checked against its release's SHA256SUMS, where there is one;
IDYLL_REQUIRE_CHECKSUMS=1 refuses one without. IDYLL_NO_BUILD_FALLBACK=1
fails rather than build a runtime with cargo.

Building needs a Rust toolchain and takes a few minutes. CARGO_TARGET_DIR,
if set, is where cargo builds.

IDYLL_HOME overrides where everything goes (default ~/.idyll).
EOF
}

# --- building ---------------------------------------------------------------

# Build the two binaries, install them, and put them on the PATH.
#
# Everything is built before anything is installed, so a build that fails
# leaves what was installed before as it was.
build_everything() {
    need_cmd cargo
    src="$(toolchain_source)"
    target="$(target_dir "$src")"

    # From the checkout's root, so cargo reads its .cargo/config.toml: all
    # three Rust workspaces build into the one target/ there, and the tests'
    # stack size is set there too. `--manifest-path` alone would not find it,
    # since cargo looks for its configuration from where it is run.
    say "building idyll, the driver (this takes a few minutes)"
    (cd "$src" && cargo build --release --manifest-path idyll-driver/Cargo.toml --bin idyll) \
        || err "could not build idyll"

    say "building idyllic, the compiler"
    (cd "$src" && cargo build --release --manifest-path compiler/Cargo.toml -p idyllic --bin idyllic) \
        || err "could not build idyllic"

    driver="$(built "$target/release/idyll")" \
        || err "idyll built, but is not in $target/release"
    compiler="$(built "$target/release/idyllic")" \
        || err "idyllic built, but is not in $target/release"

    mkdir -p "$BIN_DIR"
    install_bin "$driver" idyll
    install_bin "$compiler" idyllic
    if [ "$RUNTIMES" -eq 1 ]; then
        install_runtimes
    fi
    # what installs before this one had beside them: the Rust driver under
    # another name, and front/'s compiler, which an editor would still find
    for old in idyll-rust idyll-front; do
        rm -f "$BIN_DIR/$old" "$BIN_DIR/$old.exe" "$BIN_DIR/$old.old.exe" 2>/dev/null || true
    done

    if [ "$MODIFY_PATH" -eq 1 ]; then
        add_to_path
    fi
    say_how_to_use

    if [ "$EXTENSION" -eq 1 ]; then
        install_extension "$src"
    fi
    return 0
}

# --- the runtimes -----------------------------------------------------------

# Install `glade` and `silo` in the bin directory, where `idyll` looks for
# them first (beside itself).
#
# What is downloaded is unpacked in a directory of its own, made by mktemp,
# and removed however this ends.
install_runtimes() {
    triple="$(host_triple)"
    WORK="$(mktemp -d 2>/dev/null)" && [ -n "$WORK" ] && [ -d "$WORK" ] \
        || err "could not make a temporary directory (mktemp -d)"
    trap 'rm -rf "$WORK"' EXIT
    trap 'exit 1' HUP INT TERM
    for runtime in glade silo; do
        install_runtime "$runtime" "$triple"
    done
    if ! command -v clang >/dev/null 2>&1; then
        say ""
        say "\`clang\` is not on PATH: Silo, which builds release programs, links"
        say "with it. Glade runs programs without it."
    fi
}

# Install the runtime `$1` (glade or silo) built for the triple `$2`: from its
# repository's release, or, with no build there for this system, with cargo.
install_runtime() {
    name="$1"
    triple="$2"
    case "$name" in
        glade) repo=idyll-org/Glade ;;
        silo) repo=idyll-org/Silo ;;
    esac
    tmp="$WORK/$name"
    mkdir "$tmp" || err "could not make $tmp"
    if [ -n "$triple" ] && fetch_runtime "$name" "$repo" "$triple" "$tmp"; then
        install_bin "$(built "$tmp/$name")" "$name"
        rm -rf "$tmp"
        return 0
    fi
    rm -rf "$tmp"
    mkdir "$tmp" || err "could not make $tmp"
    [ "${IDYLL_NO_BUILD_FALLBACK:-0}" = 1 ] \
        && err "no $name released for ${triple:-this system} ($(runtime_release "$name")), and IDYLL_NO_BUILD_FALLBACK is set"
    command -v cargo >/dev/null 2>&1 \
        || err "no $name built for ${triple:-this system}, and no cargo to build it with"
    say "warning: no $name released for ${triple:-this system} ($(runtime_release "$name")): building it with cargo from https://github.com/$repo instead"
    # A version's tag is built from that tag, not from what `main` has since.
    case "$(runtime_release "$name")" in
        v*) set -- --tag "$(runtime_release "$name")" ;;
        *) set -- ;;
    esac
    cargo install --locked --git "https://github.com/$repo" "$@" --root "$tmp" "$name-cli" \
        || err "could not build $name"
    install_bin "$(built "$tmp/bin/$name")" "$name"
    rm -rf "$tmp"
}

# The release of the runtime `$1` to fetch: IDYLL_GLADE_RELEASE or
# IDYLL_SILO_RELEASE where it is set (a stable Idyll pins each runtime to a
# version's tag of its own), and RUNTIME_RELEASE otherwise.
runtime_release() {
    case "$1" in
        glade) echo "${IDYLL_GLADE_RELEASE:-$RUNTIME_RELEASE}" ;;
        silo) echo "${IDYLL_SILO_RELEASE:-$RUNTIME_RELEASE}" ;;
        *) echo "$RUNTIME_RELEASE" ;;
    esac
}

# Download and unpack the runtime `$1`'s archive for the triple `$3`, from
# the repository `$2`, into the directory `$4`: from the release
# runtime_release names, or, for `nightly`, from `edge` if there is no
# nightly yet. Fails if there is none to be had; stops the install if a
# download fails for any other reason, or is not what the release's
# SHA256SUMS says it is.
fetch_runtime() {
    name="$1"
    repo="$2"
    triple="$3"
    into="$4"
    case "$triple" in
        *-windows-*) archive="$name-$triple.zip" ;;
        *) archive="$name-$triple.tar.gz" ;;
    esac
    wanted="$(runtime_release "$name")"
    releases="$wanted"
    [ "$wanted" = nightly ] && releases="nightly edge"
    for release in $releases; do
        url="https://github.com/$repo/releases/download/$release/$archive"
        got=0
        download "$url" "$into/$archive" || got=$?
        case "$got" in
            0) ;;
            2) continue ;;
            *) err "could not download $url" ;;
        esac
        verify "$repo" "$release" "$into" "$archive"
        say "fetched $name ($release) for $triple"
        case "$archive" in
            *.zip) unpack_zip "$into" "$archive" || err "could not unpack $archive" ;;
            *) tar -xzf "$into/$archive" -C "$into" || err "could not unpack $archive" ;;
        esac
        return 0
    done
    return 1
}

# Unpack the zip archive `$2` in the directory `$1`, overwriting what is
# there. Git for Windows's bash, which the Windows runners and most Windows
# users run this script in, has no unzip, and its own tar reads no zips; but
# Windows has its own tar, bsdtar, which does, and PowerShell's
# Expand-Archive besides. So: unzip where there is one, and otherwise
# Windows's tar, or PowerShell where there is no such tar.
unpack_zip() {
    if command -v unzip >/dev/null 2>&1; then
        (cd "$1" && unzip -q -o "$2")
    elif ! on_windows; then
        say "no unzip, to unpack $2 with"
        return 1
    elif [ -x "$(cygpath -S)/tar.exe" ]; then
        (cd "$1" && "$(cygpath -S)/tar.exe" -xf "$2")
    else
        IDYLL_ZIP="$(cygpath -w "$1/$2")" IDYLL_INTO="$(cygpath -w "$1")" MSYS2_ARG_CONV_EXCL='*' \
            powershell.exe -NoProfile -NonInteractive -Command "$WINDOWS_UNZIP"
    fi
}

WINDOWS_UNZIP='
$ErrorActionPreference = "Stop"
Expand-Archive -LiteralPath $env:IDYLL_ZIP -DestinationPath $env:IDYLL_INTO -Force
'

# Check the file `$3/$4`, downloaded from the release `$2` of the repository
# `$1`, against that release's SHA256SUMS: stop if it is not what that says.
# A release with no SHA256SUMS is let through with a warning, or refused
# with IDYLL_REQUIRE_CHECKSUMS=1.
verify() {
    sums="$3/SHA256SUMS"
    got=0
    download "https://github.com/$1/releases/download/$2/SHA256SUMS" "$sums" || got=$?
    case "$got" in
        0) ;;
        2)
            [ "${IDYLL_REQUIRE_CHECKSUMS:-0}" = 1 ] \
                && err "$1's $2 release lists no SHA256SUMS, and IDYLL_REQUIRE_CHECKSUMS is set"
            say "warning: $1's $2 release lists no SHA256SUMS: $4 is not checked"
            return 0
            ;;
        *) err "could not download $1's $2 SHA256SUMS" ;;
    esac
    want="$(awk -v f="$4" '{ n = $2; sub(/^\*/, "", n) } n == f { print $1; exit }' "$sums")"
    [ -n "$want" ] || err "$1's $2 SHA256SUMS does not list $4"
    have="$(sha256_of "$3/$4")" || err "no sha256sum or shasum, to check $4 with"
    [ "$have" = "$want" ] \
        || err "$4 from $1's $2 release is not what its SHA256SUMS says (sha256 $have, not $want)"
}

# The SHA-256 of the file `$1`, in hex.
sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum < "$1" | cut -d' ' -f1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 < "$1" | cut -d' ' -f1
    else
        return 1
    fi
}

# Download `$1` to `$2`, with curl or wget, over HTTPS only. Answers 0 when
# it was downloaded, 2 when the server says there is no such file (404), and
# 1, having said why, when it failed any other way.
download() {
    if command -v curl >/dev/null 2>&1; then
        code="$(curl --proto '=https' --tlsv1.2 -sSL --retry 3 -o "$2" -w '%{http_code}' "$1")" || {
            rm -f "$2"
            return 1
        }
        case "$code" in
            200) return 0 ;;
            404) rm -f "$2"; return 2 ;;
            *) rm -f "$2"; printf 'downloading %s: HTTP %s\n' "$1" "$code" >&2; return 1 ;;
        esac
    elif command -v wget >/dev/null 2>&1; then
        log="$2.log"
        if wget -q -S -O "$2" "$1" 2>"$log"; then
            rm -f "$log"
            return 0
        fi
        rm -f "$2"
        # the last status line, after any redirect
        if grep 'HTTP/' "$log" | tail -n 1 | grep -q ' 404'; then
            rm -f "$log"
            return 2
        fi
        cat "$log" >&2
        rm -f "$log"
        return 1
    else
        err "neither curl nor wget is installed, to download the runtimes"
    fi
}

# This system's triple, as the runtimes' releases name their archives, or
# nothing if they build none for it.
host_triple() {
    arch="$(uname -m)"
    case "$arch" in
        x86_64|amd64) arch=x86_64 ;;
        aarch64|arm64) arch=aarch64 ;;
        *) return 0 ;;
    esac
    case "$(uname -s)" in
        Linux)
            if [ "$(uname -o 2>/dev/null)" = Android ]; then
                [ "$arch" = aarch64 ] && echo aarch64-linux-android
            else
                echo "$arch-unknown-linux-gnu"
            fi
            ;;
        Darwin)
            # a shell under Rosetta says x86_64 on an Apple chip
            if [ "$arch" = x86_64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null)" = 1 ]; then
                arch=aarch64
            fi
            echo "$arch-apple-darwin"
            ;;
        MINGW*|MSYS*|CYGWIN*) [ "$arch" = x86_64 ] && echo x86_64-pc-windows-msvc ;;
    esac
    return 0
}

# Where cargo puts what it builds from the checkout `$1`: CARGO_TARGET_DIR if
# it is set, which overrides .cargo/config.toml, and the checkout's target/
# otherwise. A relative one is relative to where cargo ran, the checkout.
target_dir() {
    dir="${CARGO_TARGET_DIR:-target}"
    case "$dir" in
        /*|[A-Za-z]:*) echo "$dir" ;;
        *) echo "$1/$dir" ;;
    esac
}

# The file built at `$1`, which on Windows is `$1.exe`. Fails if neither is.
#
# `.exe` is looked for first: Git Bash answers `[ -f foo ]` for a `foo.exe`
# too, and the name has to be the real one for the suffix to be kept.
built() {
    if [ -f "$1.exe" ]; then
        echo "$1.exe"
    elif [ -f "$1" ]; then
        echo "$1"
    else
        return 1
    fi
}

# Install the binary `$1` in the bin directory as `$2`, keeping its `.exe`.
#
# Copied in beside the old one and then renamed over it, so nothing ever runs a
# half-copied binary. On Windows a program that is running -- the editor's
# language server, say -- cannot be replaced, only renamed, so the old one is
# moved aside first and deleted the next time round. The `.exe` stays last in
# each name, since Git Bash's cp adds one to a copy of an `.exe` whose name
# does not end in it.
install_bin() {
    case "$1" in
        *.exe) exe=".exe" ;;
        *) exe="" ;;
    esac
    dest="$BIN_DIR/$2$exe"
    new="$BIN_DIR/$2.new$exe"
    old="$BIN_DIR/$2.old$exe"
    rm -f "$old" 2>/dev/null || true
    cp "$1" "$new" || err "could not copy $1 to $BIN_DIR"
    chmod +x "$new"
    if ! mv -f "$new" "$dest" 2>/dev/null; then
        mv -f "$dest" "$old" && mv -f "$new" "$dest" \
            || err "could not replace $dest (is it running?)"
    fi
    say "installed $dest"
}

say_how_to_use() {
    say ""
    if [ "$MODIFY_PATH" -eq 0 ]; then
        say "Add this to your PATH: $BIN_DIR"
    elif on_windows; then
        say "Open a new terminal, or in this one run:  . \"$ENV_FILE\""
    else
        say "Open a new shell, or run:  . \"$ENV_FILE\""
    fi
    say "Then \`idyll\` starts the REPL; \`idyll --help\` says what else it does."
}

# Build the VS Code extension from `$1` and install it, for someone working on
# Idyll who wants the editor to follow what they just built.
install_extension() {
    src="$1"
    dir=editors/vscode
    [ -x "$src/$dir/build.sh" ] || err "$src has no $dir/build.sh"
    say ""
    say "building $dir"
    (cd "$src" && "./$dir/build.sh") || err "could not build $dir"

    vsix="$(ls -1 "$src/$dir"/*.vsix 2>/dev/null | head -1)"
    [ -n "$vsix" ] || err "$dir built but produced no .vsix"

    if command -v code >/dev/null 2>&1; then
        say "installing $(basename "$vsix")"
        # `--force` because the version usually has not changed between two
        # local builds, and without it VS Code declines to reinstall it.
        code --install-extension "$vsix" --force >/dev/null \
            || err "could not install $(basename "$vsix")"
        say ""
        say "The extension highlights Idyll; it has no language server until the"
        say "compiler written in Idyll (IdyllBoot/) has one."
    else
        say ""
        say "\`code\` is not on PATH, so it was built but not installed:"
        say "  code --install-extension $vsix --force"
    fi
}

# Where to build from: a checkout named with --local, the checkout this script
# is in, or one fetched into $IDYLL_HOME/src. Fetching into the same place each
# time means a second run is an incremental build rather than a clean one.
toolchain_source() {
    if [ -n "$LOCAL" ]; then
        [ -f "$LOCAL/idyll-driver/Cargo.toml" ] && [ -f "$LOCAL/compiler/Cargo.toml" ] \
            || err "$LOCAL does not look like an idyll checkout (no idyll-driver/ and compiler/)"
        (cd "$LOCAL" && pwd)
        return
    fi

    # Run from inside a checkout, build that checkout: "from source" should mean
    # the source in front of you, not a fresh clone of master.
    #
    # `[ -f "$0" ]` is what tells a checkout apart from `curl … | sh`, where the
    # script is not a file on disk at all and the directory above it means
    # nothing.
    if [ "$VERSION" = "latest" ] && [ -f "$0" ]; then
        here="$(cd "$(dirname "$0")/.." 2>/dev/null && pwd)" || here=""
        if [ -n "$here" ] && [ -f "$here/idyll-driver/Cargo.toml" ] \
            && [ -f "$here/compiler/Cargo.toml" ]; then
            say "building this checkout: $here" >&2
            echo "$here"
            return
        fi
    fi

    need_cmd git
    src="$IDYLL_HOME/src"
    if [ "$VERSION" = "latest" ]; then
        ref="HEAD"
        say "fetching the latest source into $src" >&2
    else
        ref="$VERSION"
        say "fetching $VERSION into $src" >&2
    fi
    if [ -d "$src/.git" ]; then
        # The ref asked for, not whatever the clone last had: a second run with
        # a different `--version` must build that version.
        git -C "$src" fetch --depth 1 origin "$ref" >/dev/null 2>&1 \
            || err "git fetch failed (no such tag: $VERSION?)"
        git -C "$src" reset --hard FETCH_HEAD >/dev/null 2>&1 || err "git reset failed"
    else
        rm -rf "$src"
        if [ "$VERSION" = "latest" ]; then
            git clone --depth 1 "https://github.com/$REPO.git" "$src" >/dev/null 2>&1 \
                || err "git clone failed"
        else
            git clone --depth 1 --branch "$VERSION" "https://github.com/$REPO.git" "$src" \
                >/dev/null 2>&1 || err "git clone failed (no such tag: $VERSION?)"
        fi
    fi
    echo "$src"
}

# --- uninstalling -----------------------------------------------------------

# Remove the binaries and undo the PATH edits. IDYLL_HOME itself stays:
# besides bin/ it holds what projects share (git/, the compiled Std in
# cache/), which `idyll` put there and may still want.
uninstall() {
    removed=0
    for name in idyll idyll-rust idyllic idyll-front glade silo; do
        # `.exe` first, for the reason `built` gives.
        for exe in .exe ""; do
            f="$BIN_DIR/$name$exe"
            if [ -f "$f" ]; then
                rm -f "$f" || err "could not remove $f (is it running?)"
                say "removed $f"
                removed=1
            fi
            rm -f "$BIN_DIR/$name.old$exe" "$BIN_DIR/$name.new$exe" 2>/dev/null || true
        done
    done
    [ "$removed" -eq 1 ] || say "no Idyll binaries in $BIN_DIR"
    rmdir "$BIN_DIR" 2>/dev/null || true

    if [ "$MODIFY_PATH" -eq 1 ]; then
        remove_from_path
    fi
    say ""
    say "Left in place, since it holds what projects share: $IDYLL_HOME"
    say "Delete it to remove everything."
}

# --- the PATH ---------------------------------------------------------------

# The line a profile carries. It names the env file, which is what a rerun and
# the removal look for.
source_line() {
    echo ". \"$ENV_FILE\""
}

# Add the bin directory to the PATH: the env file, the profiles that source it,
# and on Windows the user PATH in the registry.
#
# The profiles are those a login or interactive shell reads. All of them that
# exist are edited: which one is read depends on the shell and on how it was
# started, and adding a line to each is cheaper than being wrong.
add_to_path() {
    write_env
    line="$(source_line)"
    # zsh, the login shell of a new macOS account, reads none of the others:
    # its user gets a ~/.zshrc if there is none.
    case "${SHELL:-}" in
        */zsh) [ -f "$HOME/.zshrc" ] || : > "$HOME/.zshrc" || err "could not write $HOME/.zshrc" ;;
    esac
    any=0
    for profile in "$HOME/.profile" "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.bash_profile"; do
        [ -f "$profile" ] || continue
        any=1
        if grep -qxF "$line" "$profile"; then
            continue
        fi
        printf '\n%s\n%s\n' "$MARK" "$line" >> "$profile" \
            || err "could not write $profile"
        say "added $BIN_DIR to PATH in $profile"
    done
    # No profile at all: make the one every shell reads, so a new terminal
    # still finds idyll.
    if [ "$any" -eq 0 ]; then
        printf '%s\n%s\n' "$MARK" "$line" > "$HOME/.profile" \
            || err "could not write $HOME/.profile"
        say "added $BIN_DIR to PATH in $HOME/.profile"
    fi

    if on_windows; then
        windows_user_path add
    fi
}

# Write the file the profiles source.
#
# It guards against adding the directory twice, so re-sourcing it -- which a
# shell does on every new terminal -- does not grow PATH.
write_env() {
    cat > "$ENV_FILE" <<EOF || err "could not write $ENV_FILE"
#!/bin/sh
# Adds idyll to PATH. Sourced from your shell profile.
case ":\${PATH}:" in
    *:"$BIN_DIR":*) ;;
    *) export PATH="$BIN_DIR:\$PATH" ;;
esac
EOF
}

# Take out what `add_to_path` put in: the line in each profile, with the marker
# above it and the blank line above that, the env file, and the registry entry.
remove_from_path() {
    line="$(source_line)"
    for profile in "$HOME/.profile" "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.bash_profile"; do
        [ -f "$profile" ] || continue
        grep -qxF "$line" "$profile" || continue
        tmp="$profile.idyll-uninstall"
        awk -v mark="$MARK" -v line="$line" '
            { l[NR] = $0 }
            END {
                for (i = 1; i <= NR; i++) if (l[i] == line) {
                    drop[i] = 1
                    if (i > 1 && l[i-1] == mark) {
                        drop[i-1] = 1
                        if (i > 2 && l[i-2] == "") drop[i-2] = 1
                    }
                }
                for (i = 1; i <= NR; i++) if (!drop[i]) print l[i]
            }' "$profile" > "$tmp" || err "could not read $profile"
        # Written back through the file rather than moved over it, which keeps
        # its permissions, and a profile that is a symlink stays one.
        cat "$tmp" > "$profile" || err "could not write $profile"
        rm -f "$tmp"
        say "removed $BIN_DIR from PATH in $profile"
    done
    rm -f "$ENV_FILE"

    if on_windows; then
        windows_user_path remove
    fi
}

on_windows() {
    case "$(uname -s)" in
        MINGW*|MSYS*|CYGWIN*) return 0 ;;
        *) return 1 ;;
    esac
}

# Add the bin directory to the user PATH in the registry, or remove it from
# there: `$1` is `add` or `remove`. Git Bash reads the profiles, but cmd,
# PowerShell, and a VS Code started from the Start menu read only this.
#
# The value is read raw, as idyllup reads it: PATH is often a REG_EXPAND_SZ
# holding entries like `%JAVA_HOME%\bin`, and reading it expanded would write
# the expansion back for good. An entry is the same directory whatever its case
# and however many slashes end it. Nothing is written when the directory is
# already there (to add) or is not (to remove).
#
# [Environment]::SetEnvironmentVariable writes it, and tells running programs
# the environment changed, so a new terminal sees it without a logout. But the
# PowerShell that comes with Windows writes it as REG_SZ, where `%VARS%` are no
# longer expanded; so a value that has some is written through the registry
# instead, and the change announced by clearing a variable that does not exist,
# which SetEnvironmentVariable announces all the same.
#
# The directory and the action are passed in the environment, which needs no
# quoting, and MSYS2_ARG_CONV_EXCL keeps Git Bash from taking the script for
# paths to convert.
windows_user_path() {
    IDYLL_PATH_ACTION="$1" IDYLL_PATH_DIR="$(cygpath -w "$BIN_DIR")" MSYS2_ARG_CONV_EXCL='*' \
        powershell.exe -NoProfile -NonInteractive -Command "$WINDOWS_USER_PATH" \
        || err "could not $1 $BIN_DIR in the user PATH"
}

WINDOWS_USER_PATH='
$ErrorActionPreference = "Stop"
$dir = $env:IDYLL_PATH_DIR
$key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment", $true)
$old = [string]$key.GetValue("Path", "", "DoNotExpandEnvironmentNames")
$slashes = [char[]]@([char]92, [char]47)
$entries = @($old -split ";" | Where-Object { $_ -ne "" })
$others = @($entries | Where-Object { $_.TrimEnd($slashes) -ine $dir.TrimEnd($slashes) })
$there = $others.Count -lt $entries.Count
if ($env:IDYLL_PATH_ACTION -eq "add") {
    if ($there) { exit 0 }
    $new = ($entries + $dir) -join ";"
    $done = "added $dir to the user PATH"
} else {
    if (-not $there) { exit 0 }
    $new = $others -join ";"
    $done = "removed $dir from the user PATH"
}
if ($new -match "%") {
    $key.SetValue("Path", $new, [Microsoft.Win32.RegistryValueKind]::ExpandString)
    [Environment]::SetEnvironmentVariable("IDYLL_PATH_CHANGED", $null, "User")
} else {
    [Environment]::SetEnvironmentVariable("Path", $new, "User")
}
$done
'

# --- helpers ----------------------------------------------------------------

need_cmd() {
    command -v "$1" >/dev/null 2>&1 || err "need $1"
}

# printf rather than echo, which in some shells (dash, the /bin/sh of Debian
# and Ubuntu) reads backslashes in what it prints -- and a Windows path is full
# of them.
say() {
    printf '%s\n' "$1"
}

err() {
    printf 'error: %s\n' "$1" >&2
    exit 1
}

main "$@"
