# The compiler flags a release is built with. Sourced by
# scripts/reproduce.sh and by the release workflow, so that the two
# cannot drift apart.
#
# The paths of the checkout and of cargo's registry end up in panic
# messages and line tables; mapping both to fixed names is what lets a
# build in one directory match a build in another.
#
# Apple's linker also writes down where every object file was, for the
# debugger to find, some of them in directories the compiler names at
# random. The debug information itself stays in those object files and
# was never in the binary, so the linker is told to leave the map out.
# (Stripping it afterwards is too late: the binary's identifier has
# already been computed over a layout that depended on it.)
release_flags() {
  flags="--remap-path-prefix=$1=/laicai --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
  if [ "$(uname)" = Darwin ]; then
    flags="$flags -Clink-arg=-Wl,-S"
  fi
  echo "$flags"
}
