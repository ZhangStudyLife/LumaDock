using System;
using System.Collections.Generic;
using System.Linq;
using System.Management;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

internal static class Displays
{
    const string Scope = @"root\WMI";
    const byte Luminance = 0x10;
    const uint InterfaceName = 1, Primary = 1;
    static readonly JavaScriptSerializer Json = new JavaScriptSerializer { RecursionLimit = 6 };

    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Monitor {
        public int Size;
        public Rect Bounds, Work;
        public uint Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Device;
    }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct DisplayDevice {
        public int Size;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Name;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Description;
        public uint Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Path;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Key;
    }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Physical {
        public IntPtr Handle;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Description;
    }

    delegate bool MonitorCallback(IntPtr handle, IntPtr dc, IntPtr rect, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonitorCallback callback, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr handle, ref Monitor info);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplayDevices(string name, uint index, ref DisplayDevice info, uint flags);
    [DllImport("dxva2.dll")] static extern bool GetNumberOfPhysicalMonitorsFromHMONITOR(IntPtr monitor, out uint count);
    [DllImport("dxva2.dll")] static extern bool GetPhysicalMonitorsFromHMONITOR(IntPtr monitor, uint count, [Out] Physical[] physical);
    [DllImport("dxva2.dll")] static extern bool DestroyPhysicalMonitor(IntPtr handle);
    [DllImport("dxva2.dll")] static extern bool GetMonitorBrightness(IntPtr handle, out uint min, out uint value, out uint max);
    [DllImport("dxva2.dll")] static extern bool SetMonitorBrightness(IntPtr handle, uint value);
    [DllImport("dxva2.dll")] static extern bool GetVCPFeatureAndVCPFeatureReply(IntPtr handle, byte code, out uint type, out uint value, out uint max);
    [DllImport("dxva2.dll")] static extern bool SetVCPFeature(IntPtr handle, byte code, uint value);

    sealed class Request {
        public string action { get; set; }
        public string id { get; set; }
        public int? value { get; set; }
        public int? delta { get; set; }
    }

    sealed class Panel {
        public string id, name, method, reason, connection;
        internal bool uncertain;
        public bool primary, @internal, writable;
        public int? value;
        internal string instance, methodsPath;
        // Dxva2 can issue zero as a valid physical monitor handle.
        internal IntPtr? handle;
        internal uint min, max;
        internal bool useVcp;
        internal byte[] levels;

        internal bool ReadExternal() {
            uint raw, kind;
            if (!handle.HasValue) return false;
            if (!useVcp && GetMonitorBrightness(handle.Value, out min, out raw, out max) && max > min && raw >= min && raw <= max) {
                value = (int)Math.Round(100.0 * (raw - min) / (max - min));
                return true;
            }
            min = 0;
            if (!GetVCPFeatureAndVCPFeatureReply(handle.Value, Luminance, out kind, out raw, out max) ||
                max == 0 || raw > max) return false;
            useVcp = true;
            value = (int)Math.Round(100.0 * raw / max);
            return true;
        }

        internal bool ReadInternal() {
            int? actual = null;
            Query("WmiMonitorBrightness", delegate(ManagementObject row) {
                if (String.Equals(instance, (string)row["InstanceName"], StringComparison.OrdinalIgnoreCase))
                    actual = Convert.ToInt32(row["CurrentBrightness"]);
            });
            value = actual;
            return actual.HasValue;
        }

        internal bool WriteInternal(int target) {
            using (var panel = new ManagementObject(methodsPath))
            using (var input = panel.GetMethodParameters("WmiSetBrightness")) {
                input["Timeout"] = (uint)0;
                input["Brightness"] = (byte)target;
                using (var result = panel.InvokeMethod("WmiSetBrightness", input, null)) {
                    // Some drivers expose a void method. A missing result still needs a readback.
                    if (result != null) foreach (PropertyData property in result.Properties) {
                        if (property.Name != "ReturnValue" || property.Value == null) continue;
                        if (property.Value is bool) return (bool)property.Value;
                        return Convert.ToUInt32(property.Value) == 0;
                    }
                }
            }
            return true;
        }

        internal string Set(int target) {
            if (!writable || !value.HasValue) return "not-writable";
            if (value == target) return null;
            bool accepted;
            if (@internal) {
                if (levels != null && levels.Length != 0)
                    target = levels.OrderBy(level => Math.Abs(level - target)).First();
                accepted = WriteInternal(target);
            } else {
                uint raw = min + (uint)Math.Round((max - min) * (target / 100.0));
                target = (int)Math.Round(100.0 * (raw - min) / (max - min));
                accepted = useVcp ? SetVCPFeature(handle.Value, Luminance, raw) : SetMonitorBrightness(handle.Value, raw);
                if (!accepted && !useVcp) {
                    useVcp=true;
                    if (ReadExternal()) {
                        raw=(uint)Math.Round(max * (target/100.0));
                        target=(int)Math.Round(100.0 * raw/max);
                        accepted=SetVCPFeature(handle.Value,Luminance,raw);
                    }
                }
            }
            bool read = false;
            foreach (int delay in new[] { 90, 170, 300, 480 }) {
                Thread.Sleep(delay);
                read = @internal ? ReadInternal() : ReadExternal();
                if (read && value == target) return accepted ? null : "write-failed";
            }
            if (!read) { value = null; writable = false; return "readback-failed"; }
            return accepted ? "readback-mismatch" : "write-failed";
        }
    }

    static void Query(string table, Action<ManagementObject> visit) {
        try {
            using (var search = new ManagementObjectSearcher(Scope, "SELECT * FROM " + table + " WHERE Active = TRUE"))
            using (var rows = search.Get())
                foreach (ManagementObject row in rows) using (row) visit(row);
        } catch (ManagementException) { }
        catch (UnauthorizedAccessException) { }
        catch (COMException) { }
    }

    // WMI appends a target index to the PnP instance. GDI supplies the same PnP
    // path with '#' separators and a GUID suffix through EDD_GET_DEVICE_INTERFACE_NAME.
    static string DeviceId(string path) {
        if (path.StartsWith(@"\\?\")) {
            var parts = path.Substring(4).Split('#');
            return String.Join(@"\", parts.Take(3)).ToUpperInvariant();
        }
        int index = path.LastIndexOf('_');
        int target;
        if (index >= 0 && Int32.TryParse(path.Substring(index + 1), out target)) path = path.Substring(0, index);
        return path.ToUpperInvariant();
    }

    static Panel GetPanel(Dictionary<string, Panel> panels, string path) {
        string id = DeviceId(path);
        Panel panel;
        if (!panels.TryGetValue(id, out panel)) {
            string[] parts = id.Split('\\');
            panel = new Panel { id = id, name = parts.Length >= 2 ? parts[1] : id };
            panels.Add(id, panel);
        }
        return panel;
    }

    static Dictionary<string, Panel> WmiPanels() {
        var panels = new Dictionary<string, Panel>(StringComparer.OrdinalIgnoreCase);
        Query("WmiMonitorConnectionParams", delegate(ManagementObject row) {
            var p = GetPanel(panels, (string)row["InstanceName"]);
            uint tech = Convert.ToUInt32(row["VideoOutputTechnology"]);
            p.@internal = tech == 0x80000000 || tech == 6 || tech == 11 || tech == 13;
        });
        Query("WmiMonitorID", delegate(ManagementObject row) {
            var p = GetPanel(panels, (string)row["InstanceName"]);
            var text = row["UserFriendlyName"] as ushort[];
            if (text == null) return;
            string name = new string(text.TakeWhile(n => n != 0).Select(n => (char)n).ToArray()).Trim();
            if (name.Length > 0) p.name = name;
        });
        Query("WmiMonitorBrightness", delegate(ManagementObject row) {
            var p = GetPanel(panels, (string)row["InstanceName"]);
            p.instance = (string)row["InstanceName"];
            p.@internal = true;
            p.value = Convert.ToInt32(row["CurrentBrightness"]);
            p.levels = row["Level"] as byte[];
        });
        Query("WmiMonitorBrightnessMethods", delegate(ManagementObject row) {
            var p = GetPanel(panels, (string)row["InstanceName"]);
            if (String.Equals(p.instance, (string)row["InstanceName"], StringComparison.OrdinalIgnoreCase))
                p.methodsPath = row.Path.Path;
        });
        return panels;
    }

    // Resolve active targets, including clones, before matching physical DDC handles.
    [StructLayout(LayoutKind.Sequential)]
    struct Adapter { public uint Low; public int High; }
    [StructLayout(LayoutKind.Sequential)]
    struct Source { public Adapter Adapter; public uint Id, Index, Flags; }
    [StructLayout(LayoutKind.Sequential)]
    struct Target {
        public Adapter Adapter;
        public uint Id, Index, Technology, Rotation, Scaling, Numerator, Denominator, Scan, Available, Flags;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Link { public Source From; public Target To; public uint Flags; }
    [StructLayout(LayoutKind.Sequential, Size = 64)]
    struct Mode {}
    [StructLayout(LayoutKind.Sequential)]
    struct Header { public int Type, Size; public Adapter Adapter; public uint Id; }
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct SourceName {
        public Header Header;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string Name;
    }
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct TargetName {
        public Header Header;
        public uint Flags, Technology;
        public ushort Manufacturer, Product;
        public uint Connector;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=64)] public string Name;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=128)] public string Path;
    }
    [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
    [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint flags, ref uint paths, [Out] Link[] links, ref uint modes, [Out] Mode[] values, IntPtr topology);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref SourceName name);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref TargetName name);

    static Dictionary<string,List<Panel>> ActivePaths(Dictionary<string,Panel> panels) {
        var groups = new Dictionary<string,List<Panel>>(StringComparer.OrdinalIgnoreCase);
        for (int attempt=0; attempt<3; ++attempt) {
            uint count, modes;
            if (GetDisplayConfigBufferSizes(2, out count, out modes) != 0) break;
            var paths = new Link[count];
            int result = QueryDisplayConfig(2, ref count, paths, ref modes, new Mode[modes], IntPtr.Zero);
            if (result == 122) continue;
            if (result != 0) break;
            foreach (var path in paths.Take((int)count)) {
                var src = new SourceName { Header = new Header { Type=1, Size=Marshal.SizeOf(typeof(SourceName)), Adapter=path.From.Adapter, Id=path.From.Id } };
                var dst = new TargetName { Header = new Header { Type=2, Size=Marshal.SizeOf(typeof(TargetName)), Adapter=path.To.Adapter, Id=path.To.Id } };
                if (DisplayConfigGetDeviceInfo(ref src)!=0 || String.IsNullOrEmpty(src.Name)) continue;
                List<Panel> group;
                if (!groups.TryGetValue(src.Name,out group)) groups[src.Name]=group=new List<Panel>();
                bool found = DisplayConfigGetDeviceInfo(ref dst)==0;
                bool stable = found && !String.IsNullOrWhiteSpace(dst.Path);
                var id = stable ? dst.Path : String.Format("TARGET:{0:x}:{1:x}:{2}",path.To.Adapter.High,path.To.Adapter.Low,path.To.Id);
                var p = GetPanel(panels,id);
                p.uncertain = !stable;
                if (found && !String.IsNullOrWhiteSpace(dst.Name)) p.name=dst.Name;
                if (!stable && p.name==id) p.name="显示设备 " + (group.Count+1);
                uint tech=path.To.Technology;
                p.@internal |= tech==0x80000000 || tech==6 || tech==11 || tech==13;
                p.connection=tech==15 ? "Miracast" : tech==16 ? "Indirect wired" : tech==17 ? "Virtual" : tech==5 ? "HDMI" : tech==10 ? "DisplayPort" : p.@internal ? "Internal" : tech.ToString();
                if (!group.Contains(p)) group.Add(p);
            }
            break;
        }
        return groups;
    }

    static void AddDesktop(IntPtr monitor, Dictionary<string, Panel> panels, List<IntPtr> handles, Dictionary<string,List<Panel>> paths) {
        var info = new Monitor { Size = Marshal.SizeOf(typeof(Monitor)) };
        if (!GetMonitorInfo(monitor, ref info)) return;
        List<Panel> group;
        if (!paths.TryGetValue(info.Device,out group)) group=new List<Panel>();
        var device = new DisplayDevice { Size = Marshal.SizeOf(typeof(DisplayDevice)) };
        for (uint i = 0; EnumDisplayDevices(info.Device, i, ref device, InterfaceName); i++) {
            if ((device.Flags & 1) == 0 || String.IsNullOrEmpty(device.Path)) continue;
            var panel=GetPanel(panels,device.Path);
            if (!group.Contains(panel)) group.Add(panel);
        }
        if (group.Count == 0) {
            var fallback = GetPanel(panels, info.Device);
            fallback.name = "显示器 " + info.Device.Replace(@"\\.\DISPLAY", "");
            fallback.uncertain=true;
            group.Add(fallback);
        }
        foreach (var p in group) p.primary = (info.Flags & Primary) != 0;
        if (group.All(p => p.@internal)) return;
        uint count;
        if (!GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, out count) || count == 0) return;
        var physical = new Physical[count];
        if (!GetPhysicalMonitorsFromHMONITOR(monitor, count, physical)) return;
        foreach (var p in physical) handles.Add(p.Handle);
        // Never send DDC to an arbitrary panel in a mirrored or tiled group.
        if (count == 1 && group.Count == 1) group[0].handle = physical[0].Handle;
        else foreach (var panel in group.Where(p => !p.@internal)) {
            var matches = physical.Where(p => String.Equals(p.Description, panel.name, StringComparison.OrdinalIgnoreCase)).ToArray();
            if (matches.Length == 1 && group.Count(p => p.name == panel.name) == 1) panel.handle = matches[0].Handle;
        }
    }

    static object Execute(Request request) {
        var handles = new List<IntPtr>();
        try {
            var panels = WmiPanels();
            var desktop = new List<IntPtr>();
            EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, delegate(IntPtr handle, IntPtr dc, IntPtr rect, IntPtr data) {
                desktop.Add(handle);
                return true;
            }, IntPtr.Zero);
            var paths = ActivePaths(panels);
            foreach (var monitor in desktop) AddDesktop(monitor, panels, handles,paths);
            var items = panels.Values.OrderByDescending(p => p.primary).ThenBy(p => p.name).ToArray();
            foreach (var p in items) {
                if (p.@internal && p.id.StartsWith("DISPLAY\\")) {
                    string key=@"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Enum\"+p.id;
                    var friendly = Microsoft.Win32.Registry.GetValue(key,"FriendlyName",null) as string;
                    var desc = Microsoft.Win32.Registry.GetValue(key,"DeviceDesc",null) as string;
                    string label=String.IsNullOrWhiteSpace(friendly) ? desc : friendly;
                    if (!String.IsNullOrWhiteSpace(label) && p.id.Split('\\')[1]==p.name) p.name=label.Split(';').Last();
                }
                p.writable = !p.uncertain && (p.@internal ? p.value.HasValue && p.methodsPath != null : p.ReadExternal());
                p.method = p.@internal ? "WMI" : p.useVcp ? "DDC/CI · VCP 10" : "DDC/CI";
                if (!p.writable) p.reason = p.uncertain ? "没有稳定的设备路径，已禁用写入。" :
                    p.@internal ? "内屏未提供可用的 WMI 亮度读写接口。" :
                    !p.handle.HasValue ? "无法唯一匹配物理显示器，已禁用写入。" :
                    "设备未响应 DDC/CI，请检查连接或菜单设置。";
            }
            string error = null;
            if (request != null && (request.action == "set" || request.action == "adjust")) {
                bool relative = request.action == "adjust";
                var panel = relative ? items.FirstOrDefault(p => p.primary) : items.FirstOrDefault(p => p.id == request.id);
                if (relative && items.Count(p=>p.primary)>1) error="ambiguous";
                else if (panel == null) error = "not-found";
                else if (relative && (!request.delta.HasValue || request.delta == 0 || request.delta < -100 || request.delta > 100))
                    error = "invalid-value";
                else if (!relative && (!request.value.HasValue || request.value < 0 || request.value > 100))
                    error = "invalid-value";
                else if (!panel.writable || !panel.value.HasValue) error = "not-writable";
                else {
                    // Derive the target from this enumeration, not a cached UI value.
                    int target = relative ? Math.Max(0, Math.Min(100, panel.value.Value + request.delta.Value)) : request.value.Value;
                    try { error = panel.Set(target); }
                    catch (Exception) { error = "write-failed"; }
                }
            } else if (request == null || request.action != "list") error = "invalid-command";
            return new { items, error };
        } finally {
            foreach (var handle in handles) DestroyPhysicalMonitor(handle);
        }
    }

    [MTAThread]
    static void Main(string[] args) {
        Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
        ManagementEventWatcher watcher=null;
        if(args.Length==1 && args[0]=="--watch"){
            try{
                watcher=new ManagementEventWatcher(Scope,"SELECT * FROM WmiMonitorBrightnessEvent");
                watcher.EventArrived+=delegate{
                    try{Console.WriteLine("{\"event\":\"brightness\"}");}catch(System.IO.IOException){}
                };
                watcher.Start();
            } catch(ManagementException){} catch(UnauthorizedAccessException){} catch(COMException){}
        }
        string line;
        while ((line = Console.ReadLine()) != null) {
            try { Console.WriteLine(Json.Serialize(Execute(Json.Deserialize<Request>(line)))); }
            catch { Console.WriteLine("{\"items\":[],\"error\":\"display-query-failed\"}"); }
        }
        if(watcher!=null)watcher.Dispose();
    }
}
