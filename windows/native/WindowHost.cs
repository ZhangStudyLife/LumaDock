using System;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using System.Drawing;
using System.Threading;

// Event notifications are separate from ordered command responses.
internal static class WindowHost
{
    delegate bool EnumCallback(IntPtr w, IntPtr context);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumCallback callback, IntPtr context);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsZoomed(IntPtr w);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr w, out Rect bounds);
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr w, uint command);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowLong(IntPtr w, int index);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr w, StringBuilder text, int size);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr w, int attribute, out int value, int size);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode)] static extern bool QueryFullProcessImageName(IntPtr process, uint flags, StringBuilder path, ref int length);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr w, int mode);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr w);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr w, ref Point position);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("dwmapi.dll")] static extern int DwmRegisterThumbnail(IntPtr destination, IntPtr source, out IntPtr handle);
    [DllImport("dwmapi.dll")] static extern int DwmUnregisterThumbnail(IntPtr handle);
    [DllImport("dwmapi.dll")] static extern int DwmQueryThumbnailSourceSize(IntPtr handle, out Size size);
    [DllImport("dwmapi.dll")] static extern int DwmUpdateThumbnailProperties(IntPtr handle, ref ThumbnailProperties properties);
    [StructLayout(LayoutKind.Sequential)]
    struct ThumbnailProperties {
        public uint Flags;
        public int Left, Top, Right, Bottom, SrcLeft, SrcTop, SrcRight, SrcBottom;
        public byte Opacity;
        public int Visible, ClientOnly;
    }

    const int ExToolWindow = 0x80, ExAppWindow = 0x40000, ExNoActivate = 0x08000000;
    const int GwlExStyle = -20, DwmCloaked = 14, Restore = 9, Minimize = 6;
    const uint Owner = 4, QueryLimited = 0x1000;
    static readonly HashSet<string> ShellClasses = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
        "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "WorkerW", "Progman", "Windows.UI.Core.CoreWindow",
        "TaskListThumbnailWnd", "MultitaskingViewFrame", "NotifyIconOverflowWindow"
    };

    static string Title(IntPtr w)
    {
        if (w == IntPtr.Zero || !IsWindowVisible(w) || w == GetShellWindow()) return null;
        int style = GetWindowLong(w, GwlExStyle);
        if ((style & (ExToolWindow | ExNoActivate)) != 0) return null;
        if ((style & ExAppWindow) == 0 && GetWindow(w, Owner) != IntPtr.Zero) return null;
        int cloaked;
        if (DwmGetWindowAttribute(w, DwmCloaked, out cloaked, sizeof(int)) == 0 && cloaked != 0) return null;
        var text = new StringBuilder(1024);
        if (GetClassName(w, text, text.Capacity) == 0 || ShellClasses.Contains(text.ToString())) return null;
        if (GetWindowText(w, text, text.Capacity) == 0) return null;
        string title = text.ToString().Trim();
        return title.Length == 0 ? null : title;
    }

    static string ImagePath(uint pid)
    {
        IntPtr handle = OpenProcess(QueryLimited, false, pid);
        if (handle == IntPtr.Zero) return "";
        try {
            var path = new StringBuilder(32768);
            int length = path.Capacity;
            return QueryFullProcessImageName(handle, 0, path, ref length) ? path.ToString() : "";
        } finally { CloseHandle(handle); }
    }

    [DllImport("dwmapi.dll", EntryPoint="DwmGetWindowAttribute")]
    static extern int FrameBounds(IntPtr w, int attribute, out Rect frame, int size);
    static object FrontFrame()
    {
        IntPtr w = GetForegroundWindow();
        uint pid;
        Rect r;
        if (w == IntPtr.Zero || IsIconic(w) || !IsWindowVisible(w) ||
            GetWindowThreadProcessId(w, out pid) == 0) return null;
        var name = new StringBuilder(256);
        GetClassName(w, name, name.Capacity);
        if (ShellClasses.Contains(name.ToString()) || name.ToString() == "#32768") return null;
        if (FrameBounds(w, 9, out r, Marshal.SizeOf(typeof(Rect))) != 0 && !GetWindowRect(w, out r)) return null;
        return new { pid, left=r.Left, top=r.Top, right=r.Right, bottom=r.Bottom, fullscreen=IsFullscreen(w) };
    }

    static bool IsFullscreen(IntPtr w)
    {
        const int GwlStyle = -16, Caption = 0x00c00000;
        Rect bounds;
        if (IsIconic(w) || (GetWindowLong(w, GwlStyle) & Caption) == Caption ||
            !GetWindowRect(w, out bounds)) return false;
        Rectangle screen = Screen.FromHandle(w).Bounds;
        return bounds.Left == screen.Left && bounds.Top == screen.Top &&
            bounds.Right == screen.Right && bounds.Bottom == screen.Bottom;
    }

    static List<object> ListWindows()
    {
        var windows = new List<object>();
        var paths = new Dictionary<uint, string>();
        EnumWindows(delegate(IntPtr w, IntPtr unused) {
            string title = Title(w);
            uint pid;
            if (title != null && GetWindowThreadProcessId(w, out pid) != 0) {
                string path;
                if (!paths.TryGetValue(pid, out path)) paths[pid] = path = ImagePath(pid);
                windows.Add(new { hwnd = w.ToInt64().ToString(CultureInfo.InvariantCulture), pid, path, title,
                    maximized = IsZoomed(w), fullscreen = IsFullscreen(w) });
            }
            return true;
        }, IntPtr.Zero);
        return windows;
    }

    static bool Toggle(string value)
    {
        long id;
        if (!long.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out id)) return false;
        IntPtr w = new IntPtr(id);
        if (Title(w) == null) return false;
        bool iconic = IsIconic(w);
        if (!iconic && GetForegroundWindow() == w) return ShowWindowAsync(w, Minimize);
        if (iconic && !ShowWindowAsync(w, Restore)) return false;
        return SetForegroundWindow(w) || GetForegroundWindow() == w;
    }

    static bool MinimizeWindow(IntPtr w)
    {
        uint pid;
        if (IsIconic(w) || Title(w) == null || GetWindowThreadProcessId(w, out pid) == 0) return false;
        string name = System.IO.Path.GetFileNameWithoutExtension(ImagePath(pid)).ToLowerInvariant();
        switch (name) {
            case "": case "lumadock": case "luma-dock": case "electron": case "mydock":
            case "dock": case "dock_64": case "shellexperiencehost": case "startmenuexperiencehost":
            case "searchhost": case "textinputhost": case "lockapp": case "systemsettingsbroker":
                return false;
        }
        return ShowWindowAsync(w, Minimize);
    }

    static bool MinimizeAll()
    {
        return EnumWindows(delegate(IntPtr w, IntPtr unused) {
            MinimizeWindow(w);
            return true;
        }, IntPtr.Zero);
    }

    // DWM requires a destination in this process. Use an owned non-activating
    // popup, aligned to the Electron client's physical pixel coordinates.
    sealed class PreviewWindow : Form {
        protected override bool ShowWithoutActivation { get { return true; } }
        protected override CreateParams CreateParams {
            get {
                var cp = base.CreateParams;
                cp.ExStyle |= ExNoActivate | ExToolWindow | 0x20; // WS_EX_TRANSPARENT
                return cp;
            }
        }
        protected override void WndProc(ref Message m) {
            if (m.Msg == 0x84) { m.Result = new IntPtr(-1); return; } // HTTRANSPARENT
            base.WndProc(ref m);
        }
    }
    sealed class OwnerHandle : IWin32Window {
        public IntPtr Handle { get; set; }
    }
    static PreviewWindow popup;
    static IntPtr thumbnail;

    // This path is only invoked by a deliberate Dock click. Never change the
    // system animation preference or intercept other applications' messages.
    static bool Animate(string line)
    {
        string[] args = line.Split(' ');
        long id;
        if (args.Length != 5 || !long.TryParse(args[1], out id)) return false;
        IntPtr w = new IntPtr(id);
        Unpreview();
        if (w != GetForegroundWindow() || IsIconic(w)) return Toggle(args[1]);
        if (Title(w) == null) return false;
        bool posted = false;
        try {
            IntPtr dock = new IntPtr(long.Parse(args[2], CultureInfo.InvariantCulture));
            var target = new Point(int.Parse(args[3]), int.Parse(args[4]));
            Rect r;
            if (dock == w || !IsWindowVisible(dock) || !ClientToScreen(dock, ref target) ||
                !GetWindowRect(w, out r) || r.Right <= r.Left || r.Bottom <= r.Top) return Toggle(args[1]);
            int width = r.Right - r.Left, height = r.Bottom - r.Top;
            popup = new PreviewWindow { FormBorderStyle = FormBorderStyle.None, ShowInTaskbar = false,
                StartPosition = FormStartPosition.Manual, BackColor = Color.Black, AutoScaleMode = AutoScaleMode.None,
                TopMost = true, Bounds = new Rectangle(r.Left, r.Top, width, height) };
            var props = new ThumbnailProperties { Flags = 1 | 4 | 8, Right = width, Bottom = height, Opacity = 255, Visible = 1 };
            if (DwmRegisterThumbnail(popup.Handle, w, out thumbnail) != 0 ||
                DwmUpdateThumbnailProperties(thumbnail, ref props) != 0) return Toggle(args[1]);
            popup.Show();
            popup.Update();
            if (GetForegroundWindow() != w || IsIconic(w)) return Toggle(args[1]);
            posted = ShowWindowAsync(w, Minimize);
            if (!posted) return Toggle(args[1]);
            var clock = System.Diagnostics.Stopwatch.StartNew();
            double finalScale = Math.Min(1.0, 20.0 / Math.Max(width, height));
            while (clock.ElapsedMilliseconds < 220) {
                double t = clock.Elapsed.TotalMilliseconds / 220.0;
                double progress = t * t * (3 - 2 * t);
                double scale = 1 - progress * (1 - finalScale);
                props.Right = Math.Max(1, (int)Math.Round(width * scale));
                props.Bottom = Math.Max(1, (int)Math.Round(height * scale));
                int x = (int)Math.Round(r.Left * (1 - progress) + (target.X - width * finalScale / 2) * progress);
                int y = (int)Math.Round(r.Top * (1 - progress) + (target.Y - height * finalScale / 2) * progress);
                popup.SetBounds(x, y, props.Right, props.Bottom);
                if (DwmUpdateThumbnailProperties(thumbnail, ref props) != 0) break;
                popup.Update();
                Thread.Sleep(8);
            }
            return true;
        } catch (Exception) {
            // After a successful minimize request, a second toggle could restore it.
            return posted || Toggle(args[1]);
        } finally { Unpreview(); }
    }

    static bool Unpreview()
    {
        if (thumbnail != IntPtr.Zero) DwmUnregisterThumbnail(thumbnail);
        thumbnail = IntPtr.Zero;
        if (popup != null) popup.Dispose();
        popup = null;
        return true;
    }

    static bool Preview(string line)
    {
        Unpreview();
        string[] parts = line.Split(' ');
        if (parts.Length != 7) return false;
        IntPtr source = new IntPtr(long.Parse(parts[1], CultureInfo.InvariantCulture));
        IntPtr owner = new IntPtr(long.Parse(parts[2], CultureInfo.InvariantCulture));
        var point = new Point(int.Parse(parts[3]), int.Parse(parts[4]));
        int width = int.Parse(parts[5]), height = int.Parse(parts[6]);
        if (source == owner || Title(source) == null || !IsWindowVisible(owner) || IsIconic(owner)
            || !ClientToScreen(owner, ref point) || width < 1 || width > 16384 || height < 1 || height > 16384) return false;
        bool ready = false;
        try {
            popup = new PreviewWindow { FormBorderStyle = FormBorderStyle.None, ShowInTaskbar = false,
                StartPosition = FormStartPosition.Manual, BackColor = Color.Black, AutoScaleMode = AutoScaleMode.None };
            Size sourceSize;
            if (DwmRegisterThumbnail(popup.Handle, source, out thumbnail) != 0 ||
                DwmQueryThumbnailSourceSize(thumbnail, out sourceSize) != 0 ||
                sourceSize.Width <= 0 || sourceSize.Height <= 0) return false;
            double scale = Math.Min((double)width / sourceSize.Width, (double)height / sourceSize.Height);
            int w = Math.Max(1, (int)Math.Round(sourceSize.Width * scale));
            int h = Math.Max(1, (int)Math.Round(sourceSize.Height * scale));
            popup.SetBounds(point.X + (width - w) / 2, point.Y + (height - h) / 2, w, h);
            var props = new ThumbnailProperties { Flags = 1 | 4 | 8, Right = w, Bottom = h, Opacity = 255, Visible = 1 };
            if (DwmUpdateThumbnailProperties(thumbnail, ref props) != 0) return false;
            popup.TopMost = true;
            popup.Show(new OwnerHandle { Handle = owner });
            ready = true;
            return true;
        } finally { if (!ready) Unpreview(); }
    }

    delegate void EventCallback(IntPtr hook, uint what, IntPtr w, int obj, int child, uint thread, uint time);
    [DllImport("user32.dll")] static extern IntPtr SetWinEventHook(uint low,uint high,IntPtr module,EventCallback callback,uint pid,uint thread,uint flags);
    [DllImport("user32.dll")] static extern bool UnhookWinEvent(IntPtr hook);
    static readonly List<IntPtr> hooks=new List<IntPtr>();
    static readonly EventCallback callback=OnWindow;
    static readonly System.Threading.Timer changes=new System.Threading.Timer(Flush,null,-1,-1);
    static int pending;
    static void Flush(object unused){
        int reason=Interlocked.Exchange(ref pending,0);
        if(reason==0)return;
        try{Console.WriteLine(reason==2 ? "{\"event\":\"windows\"}" : "{\"event\":\"frame\"}");}
        catch(System.IO.IOException){}
    }
    static void OnWindow(IntPtr hook,uint what,IntPtr w,int obj,int child,uint thread,uint time){
        if(obj!=0 || child!=0 || w==IntPtr.Zero)return;
        bool position=what==0x800b;
        if(position && w!=GetForegroundWindow())return;
        if(!position && what!=0x8001 && GetWindow(w,4)!=IntPtr.Zero)return;
        int before=position ? Interlocked.CompareExchange(ref pending,1,0) : Interlocked.Exchange(ref pending,2);
        if(before==0)changes.Change(50,Timeout.Infinite);
    }
    static void Watch(){
        foreach(uint e in new uint[]{3,0x16,0x17,0x8000,0x8001,0x8002,0x8003,0x800b,0x800c}) {
            IntPtr hook=SetWinEventHook(e,e,IntPtr.Zero,callback,0,0,2);
            if(hook!=IntPtr.Zero)hooks.Add(hook);
            else Console.WriteLine("{\"event\":\"hooks-unavailable\"}");
        }
        System.Net.NetworkInformation.NetworkChange.NetworkAddressChanged+=delegate {
            try{Console.WriteLine("{\"event\":\"network\"}");}catch(System.IO.IOException){}
        };
    }

    [STAThread]
    static void Main()
    {
        try { SetThreadDpiAwarenessContext(new IntPtr(-4)); } catch (EntryPointNotFoundException) {}
        Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
        using (var dispatcher = new Control()) {
            dispatcher.CreateControl();
            Watch();
            ThreadPool.QueueUserWorkItem(delegate {
                try { ReadCommands(dispatcher); }
                finally { dispatcher.BeginInvoke(new Action(Application.ExitThread)); }
            });
            Application.Run();
            foreach(var hook in hooks)UnhookWinEvent(hook);
            Unpreview();
        }
    }

    // Limit registry reads to Luma Dock's current and legacy per-user startup entries.
    static object LoginPaths()
    {
        var paths = new Dictionary<string,string>();
        using (var run = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run"))
        {
            if (run != null) foreach (var name in new [] { "LumaDock.Desktop", "electron.app.Electron" })
            {
                var command = run.GetValue(name) as string;
                if (String.IsNullOrWhiteSpace(command)) continue;
                var path = command.Trim().Trim('"');
                if (path.IndexOf('"') < 0 && System.IO.Path.IsPathRooted(path) &&
                    String.Equals(System.IO.Path.GetFileName(path), "LumaDock.exe", StringComparison.OrdinalIgnoreCase))
                    paths[name] = path;
            }
        }
        return paths;
    }

    static void ReadCommands(Control dispatcher)
    {
        try { SetThreadDpiAwarenessContext(new IntPtr(-4)); } catch (EntryPointNotFoundException) {}
        var json = new JavaScriptSerializer();
        string line;
        while ((line = Console.ReadLine()) != null) {
            try {
                if (line == "list") Console.WriteLine(json.Serialize(ListWindows()));
                else if (line == "login-paths") Console.WriteLine(json.Serialize(LoginPaths()));
                else if (line == "front-frame") Console.WriteLine(json.Serialize(FrontFrame()));
                else if (line == "foreground") Console.WriteLine(json.Serialize(GetForegroundWindow().ToInt64().ToString(CultureInfo.InvariantCulture)));
                else if (line == "minimize-all") Console.WriteLine(MinimizeAll() ? "true" : "false");
                else if (line.StartsWith("animate ", StringComparison.Ordinal))
                    Console.WriteLine((bool)dispatcher.Invoke(new Func<bool>(() => Animate(line))) ? "true" : "false");
                else if (line == "unpreview" || line.StartsWith("preview ", StringComparison.Ordinal))
                    Console.WriteLine((bool)dispatcher.Invoke(new Func<bool>(() => line == "unpreview" ? Unpreview() : Preview(line))) ? "true" : "false");
                else Console.WriteLine(line.StartsWith("toggle ", StringComparison.Ordinal) && Toggle(line.Substring(7)) ? "true" : "false");
            } catch (Exception) {
                Console.WriteLine(line == "list" ? "[]" : "false");
            }
        }
    }
}
