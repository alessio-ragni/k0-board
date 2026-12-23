---
name: release-public
description: Publishes the version of k0 prepared by /release-dev to everybody, for the Mac and Windows together — the candidate goes into main, the tag vX.Y.Z makes GitHub build and publish the app that every installed k0 then offers, and k0-board.com goes online with it. Stops once, before anything goes out, to show the version, what is new and what changes on the site, and waits for a yes. Run by the user as /release-public.
disable-model-invocation: true
---

# The version, to everybody

What `/release-dev` prepared and the user tried goes out. It cannot be taken back: a version that
reached people can only be followed by another one. So there is **one stop**, before the first thing
that leaves, and after the yes it goes to the end by itself.

## Before the stop: nothing leaves

**1 · There is something to publish.** `git fetch origin`; not in a worktree, nothing uncommitted.
The candidate is the one `release-candidate/*` that `origin/main` does not contain, and this
checkout is on it. Its version in `Cargo.toml` is ahead of the last tag, and `[Unreleased]` in
`CHANGELOG.md` is empty. Anything else — no candidate, work left under `[Unreleased]`, commits on
`main` that the candidate does not have — means `/release-dev` first: say so and stop.

**2 · The date.** The version's heading takes today's. If that is a change:
`chore: release x.y.z`.

**3 · Checks**, all of them again, on what will be published: `scripts/private-check.sh`,
`npm run -s site:check`, `cargo build -p k0-engine --bin fake-claude`,
`cargo test --workspace -- --include-ignored`. A red one stops everything.

**3½ · Windows**, always: a version goes out for the Mac and for Windows, or it does not go out. The
candidate is pushed (that branch by name), and its last commit is tried on GitHub's Windows — the
tests, the installer, and k0 updating itself with it:

```bash
git push origin <candidate>
gh workflow run build.yml --ref <candidate>
gh run list --workflow=build --branch <candidate> --limit 1 --json databaseId,headSha,conclusion
gh run watch <id> --exit-status            # some twenty minutes: in the background
```

A green run already there for the same `headSha` counts. A red one stops everything, the Mac too.

Green is not enough: the installer that run leaves (`gh run download <id>`) is tried on the new Windows of
the virtual machine, every point of `docs/windows-trial.md`. Not done on this candidate, or a point that does
not work: stop, and say which.

The release is signed on GitHub, and without its secrets nothing is published. `gh secret list --env release
-R alessio-ragni/k0-board` names six: `RELEASES_TOKEN` and `MACOS_CERTIFICATE`, `MACOS_CERTIFICATE_PASSWORD`, `APPLE_NOTARY_KEY`,
`APPLE_NOTARY_KEY_ID`, `APPLE_NOTARY_ISSUER`. One missing: `docs/mac.md` says how they are made; stop.

**4 · This Mac's own copy.** k0 is never offered a version equal to the one it runs, so the Mac
that tried the candidate would stay on the candidate. If any commit after the last build staged
here changes more than the date, stage the final one as `/release-dev` does in its step 7.

**5 · What changes on the site.** Compare the live sitemap with the one here and say which pages
are new, which are gone, and which read differently:

```bash
curl -fsS https://k0-board.com/sitemap.xml | diff - site/sitemap.xml
git diff --stat origin/main -- site
```

Something in the app that the new pages promise must already work: a page that talks to k0 Cloud
needs its part of the cloud in place.

## The stop

Show, short and in the user's language: the version; what is new, in five or six lines; the pages
that appear, change or go; that it reaches every installed k0 within the hour and cannot be taken
back. Then ask for a yes, and wait. A yes given before this point was for something else.

## After the yes: to the end

**6 · main.** From the candidate:

```bash
git switch main && git merge --ff-only origin/main
git merge --no-ff -m "chore: release x.y.z" <candidate>
git diff --quiet <candidate> && git push origin main
```

**7 · The tag**, which is what publishes:

```bash
git tag -a vx.y.z -m "k0 x.y.z" && git push origin vx.y.z
gh run list --workflow=release --limit 1
gh run watch <id> --exit-status            # some thirty minutes: in the background
gh release view vx.y.z -R alessio-ragni/k0-releases --json assets       # k0-x.y.z-macos.zip and k0-x.y.z-windows-setup.exe, each with its digest
```

Both files or it is not done: the workflow publishes only when it has the two. The release that people get is the one
in `alessio-ragni/k0-releases`, public and without code; the same one is made here, where k0 up to 1.4.0 looks. That
repository has to be public, or nobody downloads anything: `gh repo view alessio-ragni/k0-releases --json visibility`.

Then the zip as people get it, downloaded into a folder of its own and unpacked: `spctl --assess --type execute
--verbose=2 k0.app` says *accepted* and *Notarized Developer ID*, and `xcrun stapler validate k0.app` works.

Never `gh release create`: the workflow makes the release, with the changelog's words as its notes.

**8 · The site**, once the release is there, since its Download button points at it:
`npm run site:deploy`. It asks the live site for every address by itself; its verdict is the one to
report.

**9 · The next candidate.** New work must not land on `main`:

```bash
git branch release-candidate/<today> main && git switch release-candidate/<today>
git branch -d <candidate> && git push origin --delete <candidate>
```

If the published candidate has today's date already, make the new one from tomorrow's. `-d`, never
`-D`: it refuses a branch that was not merged, and that refusal is worth hearing.

**10 · Leave no gigabytes.** `scripts/clean.sh`, as in the last step of `/release-dev`: the checks of step 3 have
filled the disk again. The builds in `dist/` stay. It runs even when the release stopped halfway.

## When it goes wrong

| What you see | What to do |
|---|---|
| The workflow refuses the tag: it does not match the version | nothing was published: fix `Cargo.toml` on the candidate, start again from step 1, and only then move the tag |
| The workflow fails before the release exists | nothing was published: run it again if the machine failed (`gh run rerun <id>`); if k0 did, repair it and bring the next number |
| Apple refuses the app (*Checked by Apple, and zipped*) | nothing was published: its answer is in the run's log, with the file it does not like; repair it and start again |
| Windows stops because Defender finds a threat | nothing was published, the Mac's neither: `docs/windows-false-alarm.md`, with the installer of a `build` run, and `gh run rerun <id> --failed` once Microsoft has answered |
| The release is out and something is wrong | never move a tag people have: the repair is a new version |
| The release is out and the site did not go up | the version is fine: say so, repair, `npm run site:deploy` again |

## Reporting back

The version, with the address of its release and whether the Mac's zip and the Windows installer are on it; the verdict of the site;
which branch this checkout is on now; how many gigabytes were given back; anything skipped, and why. Then the lights, as below.

## The lights

The report ends with this table, every time, in the user's language, one line each and in this order.
🟢 done, 🟡 done in part or waiting on something (say what), 🔴 tried and failed (say why), ⚪ not
this command's or not planned. A line is never left out because it is grey.

| | |
|---|---|
| Local release | ⚪ not this command: `/release-dev` prepared it |
| Public release, Mac | 🟢 the tag, the release and its zip there; 🔴 with what failed |
| Public release, Windows | 🟢 tried on GitHub's Windows, and its installer in the release; 🔴 with what failed |
| Public site | 🟢 k0-board.com answers with the new pages; 🔴 with what failed |
| iPhone update | ⚪ not this command: the phones get what `/release-dev` built |
| CarPlay | ⚪ not this command: it is in the iPhone's app, which `/release-dev` installs |
| Android update | ⚪ not this command: the phones get what `/release-dev` built |
| Official Android app | ⚪ not planned: k0 Mobile does not go through the stores |
| Official iPhone app | ⚪ not planned: k0 Mobile does not go through the stores |

