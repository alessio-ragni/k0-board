# k0 tried on a new Windows

What GitHub's Windows does not see: that machine has every library on it already, nobody signs in to
Claude there and nobody clicks a tab. k0 1.4.0 went out green and could not be used: it did not open where
Microsoft's C library was missing, no tab could be clicked, and no session started with the Claude Code
of npm. So before a version goes out its installer is tried here, by Claude, on a Windows 11 of its own.

## The machine

VirtualBox (`brew install --cask virtualbox`, free), a virtual machine called `k0-windows`, driven by
`scripts/windows/vm/vm.sh` with nobody sitting at it. It is made once:

- Windows 11 for Arm64 from Microsoft's page, 4 processors, 8 GB, a 64 GB disk that grows. The disk is SATA **with
  the host's cache on and discard off** (with discard the installation stops half way; Setup does not see NVMe).
  A local user `k0`, whose password is in the machine's folder, in the file `password`; Guest Additions.
- The network card is `virtio`, with the NetKVM driver of the `virtio-win` disk. The one VirtualBox offers
  (`usbnet`) does not start, and holds the machine when it is turned off.
- The scheduled task `k0-admin`, with the highest privileges, runs `C:\trial\admin-run.ps1`: made once by hand, it
  is what `vm.sh admin` goes through.
- Git for Windows, Node and Claude Code **from npm**, and nothing else: no Visual C++ library, no k0.
- The snapshot `clean`, taken with the machine off and Claude signed in: `vm.sh reset` goes back to it.

It is Windows on Arm running k0's x64 program: Windows on x64 is GitHub's part. `K0_CLOUD=off` is set for the
user, so that nobody's board is touched.

`guestcontrol` drops spaces and a comma at the end of an argument: in the steps a space is `_`, and the keys are
called `comma`, `plus`, `minus`.

## What is tried, every time

On the installer GitHub made, never on a copy built here, with a picture of each on the story's UAT:

1. Installed on `clean`: it opens, and asks for the folder of the projects.
2. Installed over the version that is public: the stories are still there.
3. Clicks between k0, Settings, Files and three sessions; the wheel; the star; a double click to rename.
4. × on a session at rest and on one at work (Close, and Cancel): no `claude.exe` is left.
5. The window moved, maximized, minimized, closed.
6. A new story, Quick Start, an answer from Claude, a plan, Done, Resume.
7. Every key of [shortcuts.md](shortcuts.md).
8. A picture pasted, a file opened, Report a Problem looked at and not sent.
9. Claude Code from npm and from its own installer; without Claude; without Git.
10. k0 closed and opened again: the tabs with a star are back.

Then k0 updating itself, to a version made up for it, and with an installer that installs nothing. At the end
`vm.sh down`.
