#!/usr/bin/env sh
# Apply the NclRf engine patch series onto a clean Horizon checkout.
#
#   engine/apply.sh /path/to/horizon
#
# The checkout must be at the commit named by engine/pin.toml. Nothing is
# committed: the tree is left for the caller to build.
set -eu

ENGINE="${1:?usage: apply.sh <horizon-checkout>}"
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"

want="$(sed -n 's/^commit = "\(.*\)"/\1/p' "$here/pin.toml")"
have="$(git -C "$ENGINE" rev-parse HEAD)"
if [ "$want" != "$have" ]; then
    echo "pin mismatch: want $want, checkout is $have" >&2
    exit 1
fi

# The API crate is vendored into the engine workspace before the patches add it
# as a member; it is not part of the patches themselves.
rm -rf "$ENGINE/nclrf/engine-api"
mkdir -p "$ENGINE/nclrf"
cp -R "$root/api/engine-api" "$ENGINE/nclrf/engine-api"

while IFS= read -r patch; do
    [ -n "$patch" ] || continue
    file="$here/patches/$patch"
    [ -f "$file" ] || { echo "missing patch: $file" >&2; exit 1; }
    git -C "$ENGINE" apply --check "$file"
    git -C "$ENGINE" apply "$file"
    echo "applied $patch"
done < "$here/series"
