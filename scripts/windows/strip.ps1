# Asks Windows what a click on k0's title bar would hit: the k0 tab and the bug must be k0's own, and
# the empty part between them the handle the window is moved by. Until 1.5.0 all of it was the handle,
# and no tab could be clicked. The pointer is really moved: k0 answers for where it last saw it.
param([Parameter(Mandatory)][int]$Id)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Strip {
  [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr w);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr w, out Rect r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr w, ref Point p);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr w, uint m, IntPtr a, IntPtr b);
  // `x` and `y` as k0 counts them, from the left, or from the right when negative.
  public static int Hit(IntPtr w, int x, int y) {
    SetThreadDpiAwarenessContext((IntPtr)(-4));
    double s = GetDpiForWindow(w) / 96.0;
    Rect r; GetClientRect(w, out r);
    Point p; p.X = (int)(x < 0 ? r.Right + x * s : x * s); p.Y = (int)(y * s);
    ClientToScreen(w, ref p);
    SetCursorPos(p.X - 3, p.Y); mouse_event(1, 3, 0, 0, UIntPtr.Zero);
    System.Threading.Thread.Sleep(300);
    SetCursorPos(p.X, p.Y);
    System.Threading.Thread.Sleep(300);
    return (int)SendMessage(w, 0x84, IntPtr.Zero, (IntPtr)((p.Y << 16) | (p.X & 0xffff)));
  }
}
'@
foreach ($i in 1..60) {
  $window = (Get-Process -Id $Id).MainWindowHandle
  if ($window -ne 0) { break }
  Start-Sleep -Milliseconds 500
}
if ($window -eq 0) { throw 'k0 has no window' }
[Strip]::SetForegroundWindow($window) | Out-Null
Start-Sleep 2
$client = 1; $caption = 2
# The bug is left of the three buttons of the window, 34 each.
foreach ($spot in @{ name = 'the k0 tab'; x = 30; want = $client }, @{ name = 'the bug'; x = -128; want = $client }, @{ name = 'the empty bar'; x = 320; want = $caption }) {
  $hit = [Strip]::Hit($window, $spot.x, 20)
  if ($hit -ne $spot.want) { throw "a click on $($spot.name) goes to $hit and not to $($spot.want): see pressed() in app/src/desk.rs" }
  Write-Host "a click on $($spot.name): as it should be"
}
