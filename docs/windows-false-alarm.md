# When an antivirus takes k0 for a virus

k0 for Windows is not signed, and an unsigned program few people have is what antiviruses get wrong. Microsoft
looks again for free. It does not promise that the answer holds for the next version: each one may need its own.

1. **Ask the person** for the name of the threat (Windows Security → Virus & threat protection → Protection
   history), the version of k0, and where they got it.
2. **Take the file from the release**, not from them, and check it is the one that was published:
   ```
   gh release download vX.Y.Z -R alessio-ragni/k0-board -p '*-windows-setup.exe'
   shasum -a 256 k0-X.Y.Z-windows-setup.exe
   gh release view vX.Y.Z -R alessio-ragni/k0-board --json assets -q '.assets[]|.name+" "+.digest'
   ```
   If their file is a different one, stop: it is not k0, and the antivirus may be right.
3. **Send it** at <https://www.microsoft.com/wdsi/filesubmission> as *Software developer*, *incorrectly detected*,
   with the name of the threat. Signed in, the answer can be followed. Words that do:
   > k0 is a desktop app for people who work with Claude Code (https://k0-board.com). This is its installer, made
   > with Inno Setup by our public release workflow; the source is at https://github.com/alessio-ragni/k0-board.
   > Microsoft Defender reports it as <threat name> on a customer's computer. It is a false positive: please
   > review it and remove the detection.
4. **When Microsoft has answered**, the person updates Defender (Virus & threat protection → Protection updates)
   and installs again. Nobody is told to switch the antivirus off.
