using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

internal static class Audio
{
    const int Render = 0, ConsoleRole = 0, Multimedia = 1, Communications = 2;
    const uint Active = 1, AllContexts = 23;

    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
    class Enumerator {}
    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDevices {
        void EnumAudioEndpoints(int flow, uint mask, out IEndpoints collection);
        void GetDefaultAudioEndpoint(int flow, int role, out IDevice device);
        void GetDevice([MarshalAs(UnmanagedType.LPWStr)]string id, out IDevice device);
    }
    [ComImport, Guid("0BD7A1BE-7A1A-44DB-8397-CC5392387B5E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IEndpoints {
        void GetCount(out uint count);
        void Item(uint index, out IDevice device);
    }
    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDevice {
        void Activate(ref Guid iid, uint context, IntPtr parameters, [MarshalAs(UnmanagedType.IUnknown)] out object instance);
        void OpenPropertyStore(uint mode, out IPropertyStore store);
        void GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
    }
    [StructLayout(LayoutKind.Sequential)]
    struct PropertyKey {
        public Guid format;
        public uint index;
    }
    [StructLayout(LayoutKind.Explicit, Size=24)]
    struct PropVariant {
        [FieldOffset(0)] public ushort type;
        [FieldOffset(8)] public IntPtr value;
    }
    [DllImport("ole32.dll")] static extern int PropVariantClear(ref PropVariant value);
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPropertyStore {
        void GetCount(out uint count);
        void GetAt(uint index, out PropertyKey key);
        void GetValue(ref PropertyKey key, out PropVariant value);
    }
    [ComImport, Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMeter {
        void GetPeakValue(out float value);
    }

    // Windows' non-public policy interface. Only SetDefaultEndpoint is invoked.
    [ComImport, Guid("870AF99C-171D-4F9E-AF0D-E63DF40C2BC9")]
    class PolicyClient {}
    [ComImport, Guid("F8679F50-850A-41CF-9C72-430F290290C8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPolicyConfig {
        void GetMixFormat();
        void GetDeviceFormat();
        void ResetDeviceFormat();
        void SetDeviceFormat();
        void GetProcessingPeriod();
        void SetProcessingPeriod();
        void GetShareMode();
        void SetShareMode();
        void GetPropertyValue();
        void SetPropertyValue();
        void SetDefaultEndpoint([MarshalAs(UnmanagedType.LPWStr)] string id, int role);
    }

    sealed class Item {
        public string id, name;
        public bool active, playing;
    }
    static void Release(object value) { if (value != null) Marshal.ReleaseComObject(value); }

    static string GetDefault(IDevices devices, int role)
    {
        IDevice device = null;
        try {
            devices.GetDefaultAudioEndpoint(Render, role, out device);
            string id;
            device.GetId(out id);
            return id;
        } catch (COMException e) {
            if (e.ErrorCode == unchecked((int)0x80070490)) return null; // E_NOTFOUND
            throw;
        } finally { Release(device); }
    }

    static string FriendlyName(IDevice device)
    {
        IPropertyStore store = null;
        var key = new PropertyKey { format = new Guid("A45C254E-DF1C-4EFD-8020-67D146A850E0"), index = 14 };
        var value = new PropVariant();
        try {
            device.OpenPropertyStore(0, out store);
            store.GetValue(ref key, out value);
            string name = value.type == 31 ? Marshal.PtrToStringUni(value.value) : null;
            if (!string.IsNullOrWhiteSpace(name)) return name.Trim();
        } catch (COMException) { /* Retain the endpoint even if it has no display name. */ }
        finally { PropVariantClear(ref value); Release(store); }
        return "音频输出";
    }

    // An endpoint driver can block indefinitely on activation. A blocked
    // meter must never prevent enumeration, selection or other endpoint reads.
    static readonly Dictionary<string,Task<bool>> meters = new Dictionary<string,Task<bool>>();
    static bool Playing(string id) {
        IDevices devices=null;
        IDevice device=null;
        object instance=null;
        try {
            devices=(IDevices)new Enumerator();
            devices.GetDevice(id,out device);
            var guid=typeof(IMeter).GUID;
            device.Activate(ref guid, AllContexts, IntPtr.Zero, out instance);
            for (int i=0; i<5; i++) {
                if (i!=0) Thread.Sleep(15);
                float peak;
                ((IMeter)instance).GetPeakValue(out peak);
                if (peak>0.0001f) return true;
            }
        } catch (COMException) {}
        finally {Release(instance);Release(device);Release(devices);}
        return false;
    }
    static List<Item> Read(IDevices devices) {
        string current=GetDefault(devices,Multimedia);
        var items=new List<Item>();
        IEndpoints endpoints=null;
        try {
            devices.EnumAudioEndpoints(Render,Active,out endpoints);
            uint count;
            endpoints.GetCount(out count);
            for(uint i=0;i<count;++i){
                IDevice device=null;
                try {
                    endpoints.Item(i,out device);
                    string id;
                    device.GetId(out id);
                    items.Add(new Item{id=id,name=FriendlyName(device),active=id==current});
                } catch(COMException) {}
                finally {Release(device);}
            }
        } finally {Release(endpoints);}
        foreach(var stale in meters.Keys.Where(key=>meters[key].IsCompleted).ToArray()) meters.Remove(stale);
        foreach(var item in items) {
            string id=item.id;
            if(!meters.ContainsKey(id)) meters[id]=Task.Run(()=>Playing(id));
        }
        try { Task.WaitAll(items.Select(item=>(Task)meters[item.id]).ToArray(),250); }
        catch(AggregateException) {}
        foreach(var item in items){
            var job=meters[item.id];
            if(job.Status==TaskStatus.RanToCompletion) item.playing=job.Result;
        }
        // Assign duplicate labels in stable endpoint order before moving the default to the top.
        foreach (var group in items.GroupBy(x => x.name, StringComparer.OrdinalIgnoreCase).Where(g => g.Count() > 1)) {
            int number = 0;
            foreach (var item in group.OrderBy(x => x.id, StringComparer.Ordinal))
                item.name += " · " + (++number);
        }
        return items.OrderByDescending(x => x.active).ThenBy(x => x.name, StringComparer.CurrentCultureIgnoreCase).ToList();
    }

    static string Select(IDevices devices, string id)
    {
        IPolicyConfig policy = null;
        try {
            string previousComm = GetDefault(devices, Communications);
            policy = (IPolicyConfig)new PolicyClient();
            try {
            if (GetDefault(devices, ConsoleRole) != id) policy.SetDefaultEndpoint(id, ConsoleRole);
            if (GetDefault(devices, Multimedia) != id) policy.SetDefaultEndpoint(id, Multimedia);
            for (int i = 0; i < 10; ++i) {
                if (GetDefault(devices, Multimedia) == id && GetDefault(devices, ConsoleRole) == id) break;
                Thread.Sleep(50);
            }
            } finally {
            // If Windows followed the new playback endpoint automatically, preserve the
            // old communications route. Don't override unrelated external changes.
            if (previousComm != null && previousComm != id && GetDefault(devices, Communications) == id)
                policy.SetDefaultEndpoint(previousComm, Communications);
            }
            if (GetDefault(devices, Communications) != previousComm)
                return "通信设备发生变化，请在 Windows 声音设置中核对。";
            if (GetDefault(devices, Multimedia) != id || GetDefault(devices, ConsoleRole) != id)
                return "未能确认新的默认播放设备，请检查设备连接。";
            return null;
        } catch (Exception) {
            return "Windows 未能切换默认播放设备，请在系统声音设置中选择。";
        } finally { Release(policy); }
    }

    static object Run(Dictionary<string, string> request)
    {
        string action, id;
        request.TryGetValue("action", out action);
        request.TryGetValue("id", out id);
        IDevices devices = null;
        try {
            devices = (IDevices)new Enumerator();
            var items = Read(devices);
            if (action == "list") return new { items };
            if (action != "select") return new { items, error = "不支持的音频操作。" };
            if (!items.Exists(x => x.id == id)) return new { items, error = "所选设备已不可用，请刷新列表。" };
            string error = Select(devices, id);
            items = Read(devices);
            if (error == null && !items.Exists(x => x.id == id && x.active)) error = "未能确认新的默认播放设备。";
            return new { items, error };
        } finally { Release(devices); }
    }

    [MTAThread]
    static void Main()
    {
        Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
        var json = new JavaScriptSerializer();
        string line;
        while ((line = Console.ReadLine()) != null) {
            try { Console.WriteLine(json.Serialize(Run(json.Deserialize<Dictionary<string,string>>(line)))); }
            catch (Exception e) {
                Console.WriteLine(json.Serialize(new { items = new object[0], error = "无法读取音频输出，请检查 Windows 音频服务。", diagnostic=e.GetType().Name, hr=e.HResult, method=e.TargetSite.Name }));
            }
        }
    }
}
