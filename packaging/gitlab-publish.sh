#!/bin/sh
# Add one file to the GitLab release for a tag, creating the release when it is the first.
# Usage: packaging/gitlab-publish.sh <tag> <file> <label>     (inside a GitLab CI job)
set -eu
TAG="$1"; FILE="$2"; LABEL="$3"
NAME="$(basename "$FILE")"
API="$CI_API_V4_URL/projects/$CI_PROJECT_ID"
PACKAGE="$API/packages/generic/bang-on-pro/${TAG#v}/$NAME"

# Prints the HTTP status; the reply goes to reply.json.
call() { curl -sS --retry 3 -o reply.json -w '%{http_code}' --header "JOB-TOKEN: $CI_JOB_TOKEN" "$@"; }
fail() { echo "$1 failed (HTTP $2):"; cat reply.json; exit 1; }

code="$(call --upload-file "$FILE" "$PACKAGE")"
[ "$code" = 201 ] || [ "$code" = 200 ] || fail "upload" "$code"

code="$(call "$API/releases/$TAG")"
if [ "$code" = 404 ]; then
  code="$(call --request POST --data-urlencode "tag_name=$TAG" --data-urlencode "name=Bang On Pro $TAG" \
    --data-urlencode "description=Bang On Pro $TAG" "$API/releases")"
  [ "$code" = 201 ] || [ "$code" = 409 ] || fail "creating the release" "$code"
elif [ "$code" != 200 ]; then
  fail "reading the release" "$code"
fi

# The link serves the newest upload of this name, so it only has to be added once.
code="$(call "$API/releases/$TAG/assets/links")"
[ "$code" = 200 ] || fail "reading the release links" "$code"
if grep -q "/$NAME\"" reply.json; then
  echo "$NAME is already on the release; its file was replaced"
else
  code="$(call --request POST --data-urlencode "name=$LABEL: $NAME" --data-urlencode "url=$PACKAGE" \
    --data-urlencode "direct_asset_path=/$NAME" --data "link_type=package" "$API/releases/$TAG/assets/links")"
  [ "$code" = 201 ] || fail "adding the link" "$code"
fi
echo "$CI_PROJECT_URL/-/releases/$TAG/downloads/$NAME"
