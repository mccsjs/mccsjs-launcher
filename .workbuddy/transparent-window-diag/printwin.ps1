param([string]$Out = "C:\Users\mccsjs\AppData\Local\Temp\printwin.png")
Add-Type @'
using System; using System.Runtime.InteropServices;
public class P {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
'@;
[P]::SetProcessDPIAware() | Out-Null;
Add-Type -AssemblyName System.Drawing;
$p = Get-Process basalt-launcher -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1;
if (-not $p) { Write-Output 'NO WINDOW'; exit 1 }
$h = $p.MainWindowHandle
$r = New-Object P+RECT; [P]::GetWindowRect($h, [ref]$r) | Out-Null;
$w = $r.Right - $r.Left; $ht = $r.Bottom - $r.Top
$bmp = New-Object System.Drawing.Bitmap $w, $ht
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
$ok = [P]::PrintWindow($h, $hdc, 2)
$g.ReleaseHdc($hdc)
$bmp.Save($Out)
$c1 = $bmp.GetPixel([int]($w*0.5), [int]($ht*0.5))
$c2 = $bmp.GetPixel([int]($w*0.15), [int]($ht*0.5))
$c3 = $bmp.GetPixel([int]($w*0.85), [int]($ht*0.5))
Write-Output ("PRINTWIN ok=$ok center=$($c1.R),$($c1.G),$($c1.B) left=$($c2.R),$($c2.G),$($c2.B) right=$($c3.R),$($c3.G),$($c3.B)")
Write-Output "SAVED $Out"
