# DirectX로 화면을 계속 내보내다가 10초마다 잠깐 멈추는 창. 그래픽카드가 없어도 돈다.
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
public static class Fake {
  [StructLayout(LayoutKind.Sequential)]
  struct Desc { public uint w, h, num, den, format, scan, scaling, samples, quality, usage, buffers; public IntPtr window; public int windowed; public uint effect, flags; }
  [DllImport("d3d11.dll")]
  static extern int D3D11CreateDeviceAndSwapChain(IntPtr adapter, int driver, IntPtr software, uint flags, IntPtr levels, uint n, uint sdk, ref Desc d, out IntPtr chain, out IntPtr device, IntPtr level, out IntPtr context);
  [UnmanagedFunctionPointer(CallingConvention.StdCall)]
  delegate int Present(IntPtr self, uint sync, uint flags);
  public static void Run() {
    var f = new Form { Text = "fake game", FormBorderStyle = FormBorderStyle.None, WindowState = FormWindowState.Maximized, TopMost = true };
    f.Show(); f.Activate();
    var d = new Desc { w = 640, h = 360, format = 28, samples = 1, usage = 0x20, buffers = 2, window = f.Handle, windowed = 1, effect = 4 };
    IntPtr chain, device, context;
    Marshal.ThrowExceptionForHR(D3D11CreateDeviceAndSwapChain(IntPtr.Zero, 5, IntPtr.Zero, 0, IntPtr.Zero, 0, 7, ref d, out chain, out device, IntPtr.Zero, out context));
    var present = (Present)Marshal.GetDelegateForFunctionPointer(Marshal.ReadIntPtr(Marshal.ReadIntPtr(chain), 8 * IntPtr.Size), typeof(Present));
    var next = DateTime.Now.AddSeconds(30);
    while (!f.IsDisposed) {
      Application.DoEvents();
      present(chain, 0, 0);
      Thread.Sleep(10);
      if (DateTime.Now > next) { next = DateTime.Now.AddSeconds(10); Thread.Sleep(400); }
    }
  }
}
'@
[Fake]::Run()
