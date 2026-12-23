# Real clicks and keys on the desktop, one step after the other:
#   click:x,y  double:x,y  right:x,y  drag:x,y,x2,y2  wheel:x,y,notches  key:ctrl+shift+t  type:words_with_these_for_spaces  wait:ms  shot:n (a picture, C:\trial\s_n.png)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace K -Name U -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
[DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
[DllImport("user32.dll")] public static extern short VkKeyScan(char c);
[DllImport("user32.dll")] public static extern uint MapVirtualKey(uint c, uint t);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern uint SendInput(uint n, INPUT[] i, int size);
[StructLayout(LayoutKind.Sequential)] public struct KI { public ushort vk; public ushort scan; public uint flags; public uint time; public IntPtr extra; }
[StructLayout(LayoutKind.Explicit, Size=40)] public struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public KI ki; }
public static void Uni(char c) { var a = new INPUT[2]; a[0].type=1; a[0].ki.scan=c; a[0].ki.flags=4; a[1].type=1; a[1].ki.scan=c; a[1].ki.flags=6; SendInput(2,a,40); }
'@
[K.U]::SetProcessDPIAware() | Out-Null
$vk = @{ ctrl=0x11; shift=0x10; alt=0x12; win=0x5B; enter=0x0D; esc=0x1B; tab=0x09; space=0x20; back=0x08; del=0x2E; left=0x25; up=0x26; right=0x27; down=0x28; home=0x24; end=0x23; pageup=0x21; pagedown=0x22; comma=0xBC; plus=0xBB; minus=0xBD }
foreach ($i in 1..12) { $vk["f$i"] = 0x6F + $i }
$ext = 0x25,0x26,0x27,0x28,0x2E,0x24,0x23,0x21,0x22,0x5B
function Go($x, $y) { [K.U]::SetCursorPos($x - 2, $y) | Out-Null; Start-Sleep -Milliseconds 40; [K.U]::SetCursorPos($x, $y) | Out-Null; [K.U]::mouse_event(1, 1, 0, 0, 0); Start-Sleep -Milliseconds 80 }
function Press($down, $up) { [K.U]::mouse_event($down, 0, 0, 0, 0); Start-Sleep -Milliseconds 50; [K.U]::mouse_event($up, 0, 0, 0, 0) }
function Key($k, $f) { if ($ext -contains $k) { $f = $f -bor 1 }; [K.U]::keybd_event($k, [K.U]::MapVirtualKey($k, 0), $f, 0); Start-Sleep -Milliseconds 25 }
foreach ($step in $args) {
  $what, $rest = $step -split ':', 2
  $n = if ($what -in 'click','double','right','drag','wheel','move') { $rest -split ',' | ForEach-Object { [int]$_ } }
  switch ($what) {
    move { Go $n[0] $n[1] }
    click { Go $n[0] $n[1]; Press 2 4 }
    right { Go $n[0] $n[1]; Press 8 16 }
    double { Go $n[0] $n[1]; Press 2 4; Start-Sleep -Milliseconds 80; Press 2 4 }
    wheel { Go $n[0] $n[1]; [K.U]::mouse_event(0x800, 0, 0, 120 * $n[2], 0) }
    drag { Go $n[0] $n[1]; [K.U]::mouse_event(2, 0, 0, 0, 0); foreach ($i in 1..15) { [K.U]::SetCursorPos($n[0] + ($n[2] - $n[0]) * $i / 15, $n[1] + ($n[3] - $n[1]) * $i / 15) | Out-Null; [K.U]::mouse_event(1, 0, 0, 0, 0); Start-Sleep -Milliseconds 25 }; [K.U]::mouse_event(4, 0, 0, 0, 0) }
    type { foreach ($c in $rest.Replace('_', ' ').ToCharArray()) { [K.U]::Uni($c); Start-Sleep -Milliseconds 12 } }
    shot {
      $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $i = [Drawing.Bitmap]::new($b.Width, $b.Height); $g = [Drawing.Graphics]::FromImage($i)
      $g.CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("C:\trial\s_$rest.png"); $g.Dispose(); $i.Dispose()
    }
    wait { Start-Sleep -Milliseconds ([int]$rest) }
    key {
      $ks = $rest -split '\+(?=.)' | ForEach-Object { if ($vk.ContainsKey($_)) { $vk[$_] } else { [K.U]::VkKeyScan($_[0]) -band 0xff } }
      foreach ($k in $ks) { Key $k 0 }; [array]::Reverse($ks); foreach ($k in $ks) { Key $k 2 }
    }
    default { throw "no such step: $step" }
  }
  Start-Sleep -Milliseconds 150
}
