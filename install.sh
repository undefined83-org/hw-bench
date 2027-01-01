#!/bin/sh
# Downloads the newest vpsmeter into the current folder and checks it. Installs nothing and needs no root.
set -eu
from=${VPSMETER_FROM:-https://github.com/undefined83-org/vpsmeter/releases/latest/download}
main() {
  [ "$(uname -s)" = Linux ] || { echo 'vpsmeter runs on Linux.' >&2; exit 1; }
  case "$(uname -m)" in
    x86_64 | amd64) file=vpsmeter-x86_64 ;;
    aarch64 | arm64) file=vpsmeter-aarch64 ;;
    *) echo "There is no vpsmeter for $(uname -m)." >&2; exit 1 ;;
  esac
  tmp=$(mktemp -d)
  trap 'rm -rf "${tmp:?}"' EXIT
  for f in "$file" SHA256SUMS; do
    if command -v curl >/dev/null; then curl -fsSL "$from/$f" -o "$tmp/$f"; else wget -qO "$tmp/$f" "$from/$f"; fi
  done
  (cd "$tmp" && grep " $file\$" SHA256SUMS | sha256sum -c - >/dev/null) || { echo 'The checksum does not match. Nothing was saved.' >&2; exit 1; }
  chmod 755 "$tmp/$file"
  mv "$tmp/$file" ./vpsmeter
  echo 'Saved ./vpsmeter. Start it with: ./vpsmeter'
}
main
