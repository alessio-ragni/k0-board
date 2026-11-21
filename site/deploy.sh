#!/bin/sh
# Puts k0-board.com online: refuses a site that was not rebuilt, publishes `site/` to Firebase Hosting
# (project and site `k0-board`, see firebase.json for what is left out), and then asks the live site
# for every address in the sitemap. A release Firebase calls a success is not yet a site that
# answers, so the last step is the one that decides.
#
#   npm run site:deploy
#   K0_SITE_URL=https://k0-board.web.app npm run site:deploy   # check the provisional address instead
#
# Needs gcloud signed in as the ISH Consulting account under ~/.config/gcloud-ish (see docs/cloud.md).
# Nothing here is secret, and no key lives in the repository or on GitHub.
set -eu

cd "$(dirname "$0")"
BASE="${K0_SITE_URL:-https://k0-board.com}"
FIREBASE_TOOLS=firebase-tools@15.35.0

node build.mjs --check

export GOOGLE_APPLICATION_CREDENTIALS="${GOOGLE_APPLICATION_CREDENTIALS:-$HOME/.config/gcloud-ish/application_default_credentials.json}"
export GOOGLE_CLOUD_QUOTA_PROJECT=k0-board
(cd .. && npx -y "$FIREBASE_TOOLS" deploy --only hosting --project k0-board --non-interactive)

BAD=0
for U in $(sed -n 's:.*<loc>https\://k0-board\.com\(.*\)</loc>.*:\1:p' sitemap.xml); do
  CODE=$(curl -s -o /dev/null -w '%{http_code}' "$BASE$U")
  echo "$CODE $BASE$U"
  [ "$CODE" = 200 ] || BAD=1
done
# The sitemap online must be this one: an old copy answering 200 everywhere would hide a
# release that never arrived.
curl -fsS "$BASE/sitemap.xml" | cmp -s - sitemap.xml || { echo 'the live sitemap is not this one' >&2; BAD=1; }
[ "$BAD" = 0 ] && echo "$BASE is up to date."
exit "$BAD"
