#!/bin/sh
# Makes an invite for someone in the box and opens it in this Mac's browser, without showing it here.
# "./invite.sh NAME copy" puts the link on the clipboard instead, to send to them.
# On anything but a Mac it prints the link.
set -eu
cd "$(dirname "$0")"
name=${1:?Whose invite?}
case $name in *[!A-Za-z]*) echo "A name has only letters." >&2; exit 1 ;; esac
config=wrangler.live.jsonc
[ -f "$config" ] || { echo "There is no $config yet. The README says how to make it." >&2; exit 1; }
site=$(sed -n 's/.*"SITE": "\(.*\)".*/\1/p' "$config")
[ -n "$site" ] || { echo "$config has no SITE." >&2; exit 1; }
code=$(openssl rand -base64 32 | tr '+/' '-_' | tr -d '=\n')
hash=$(printf %s "$code" | openssl dgst -sha256 -binary | openssl base64 | tr '+/' '-_' | tr -d '=\n')
changed=$(npx wrangler d1 execute DB --config "$config" --remote --json --command \
  "UPDATE people SET invite_hash = '$hash', invite_expires = unixepoch() + 259200 WHERE name = '$name' RETURNING name")
case $changed in *"\"name\": \"$name\""*) ;; *) echo "There is nobody named $name in the box." >&2; exit 1 ;; esac
if [ "$(uname)" != Darwin ]; then
  echo "The link for $name works once, within three days: $site/setup#$code"
elif [ "${2:-}" = copy ]; then
  printf %s "$site/setup#$code" | pbcopy
  echo "The link for $name is on the clipboard. It works once, within three days."
else
  open "$site/setup#$code"
  echo "Opened the invite for $name in the browser."
fi
