using System;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Windows.Devices.Radios;
using Windows.Foundation;

public static class Controls
{
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
    class MMDeviceEnumerator {}

    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDeviceEnumerator
    {
        void EnumAudioEndpoints(int flow, uint stateMask, out IntPtr devices);
        void GetDefaultAudioEndpoint(int flow, int role, out IMMDevice device);
        void GetDevice(IntPtr id, out IMMDevice device);
        void RegisterEndpointNotificationCallback(IDevicesChanged callback);
        void UnregisterEndpointNotificationCallback(IDevicesChanged callback);
    }

    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDevice
    {
        void Activate(ref Guid iid, uint context, IntPtr parameters, [MarshalAs(UnmanagedType.IUnknown)] out object endpoint);
    }

    [ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAudioEndpointVolume
    {
        void RegisterControlChangeNotify(IVolumeChanged callback);
        void UnregisterControlChangeNotify(IVolumeChanged callback);
        void GetChannelCount(out uint count);
        void SetMasterVolumeLevel(float decibels, IntPtr context);
        void SetMasterVolumeLevelScalar(float scalar, IntPtr context);
        void GetMasterVolumeLevel(out float decibels);
        void GetMasterVolumeLevelScalar(out float scalar);
        void SetChannelVolumeLevel(uint channel, float decibels, IntPtr context);
        void SetChannelVolumeLevelScalar(uint channel, float scalar, IntPtr context);
        void GetChannelVolumeLevel(uint channel, out float decibels);
        void GetChannelVolumeLevelScalar(uint channel, out float scalar);
        void SetMute([MarshalAs(UnmanagedType.Bool)] bool muted, IntPtr context);
        void GetMute([MarshalAs(UnmanagedType.Bool)] out bool muted);
    }

    [ComVisible(true), Guid("7991EEC9-7E89-4D85-8390-6C703CEC60C0"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IDevicesChanged {
        [PreserveSig] int OnDeviceStateChanged(IntPtr id,uint state);
        [PreserveSig] int OnDeviceAdded(IntPtr id);
        [PreserveSig] int OnDeviceRemoved(IntPtr id);
        [PreserveSig] int OnDefaultDeviceChanged(int flow,int role,IntPtr id);
        [PreserveSig] int OnPropertyValueChanged(IntPtr id,PropertyKey key);
    }
    [StructLayout(LayoutKind.Sequential)]
    public struct PropertyKey {public Guid Format; public uint Id;}
    [ComVisible(true), Guid("657804FA-D6AD-4496-8A60-352752AF4F89"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IVolumeChanged {
        [PreserveSig] int OnNotify(IntPtr data);
    }
    [ComVisible(true),ClassInterface(ClassInterfaceType.None)]
    public sealed class Watch : IDevicesChanged, IVolumeChanged {
        int dirty;
        readonly Timer timer;
        IMMDeviceEnumerator devices;
        IAudioEndpointVolume volume;
        public Watch() { timer=new Timer(Notify,null,Timeout.Infinite,Timeout.Infinite); }
        void Notify(object unused) {
            int kind=Interlocked.Exchange(ref dirty,0);
            if (kind==0) return;
            try { Console.WriteLine(kind==2 ? "{\"event\":\"outputs\"}" : "{\"event\":\"volume\"}"); }
            catch (System.IO.IOException) {}
        }
        int Change(bool topology) {
            int previous = topology ? Interlocked.Exchange(ref dirty,2) : Interlocked.CompareExchange(ref dirty,1,0);
            if (previous==0) timer.Change(65,Timeout.Infinite);
            return 0;
        }
        public int OnDeviceStateChanged(IntPtr id,uint state) {return Change(true);}
        public int OnDeviceAdded(IntPtr id) {return Change(true);}
        public int OnDeviceRemoved(IntPtr id) {return Change(true);}
        public int OnDefaultDeviceChanged(int flow,int role,IntPtr id) {return flow==0 && role==1 ? Change(true) : 0;}
        public int OnPropertyValueChanged(IntPtr id,PropertyKey key) {return key.Id==14 ? Change(true) : 0;}
        public int OnNotify(IntPtr data) {return Change(false);}
        public void Bind() {
            IMMDevice device=null;
            try {
                if (devices==null) {
                    devices=(IMMDeviceEnumerator)new MMDeviceEnumerator();
                    devices.RegisterEndpointNotificationCallback(this);
                }
                if (volume!=null) {
                    try {volume.UnregisterControlChangeNotify(this);} catch(COMException){}
                    Marshal.ReleaseComObject(volume);
                    volume=null;
                }
                devices.GetDefaultAudioEndpoint(0,1,out device);
                var iid=typeof(IAudioEndpointVolume).GUID;
                object endpoint;
                device.Activate(ref iid,23,IntPtr.Zero,out endpoint);
                volume=(IAudioEndpointVolume)endpoint;
                volume.RegisterControlChangeNotify(this);
            } catch(COMException) {}
            finally {if(device!=null) Marshal.ReleaseComObject(device);}
        }
    }

    static T WaitAsync<T>(IAsyncOperation<T> operation, int timeoutMs)
    {
        if (operation.Status == AsyncStatus.Started) {
            using (var done = new ManualResetEventSlim(false)) {
                operation.Completed = delegate { done.Set(); };
                if (operation.Status == AsyncStatus.Started && !done.Wait(timeoutMs)) {
                    operation.Cancel();
                    throw new TimeoutException("radio-timeout");
                }
            }
        }
        if (operation.Status != AsyncStatus.Completed) {
            throw operation.ErrorCode ?? new InvalidOperationException("radio-failed");
        }
        return operation.GetResults();
    }

    static bool? GetRadioState(IReadOnlyList<Radio> devices, RadioKind kind)
    {
        bool? state = null;
        foreach (var device in devices) {
            if (device.Kind != kind) continue;
            if (device.State == RadioState.On) return true;
            if (device.State == RadioState.Off || device.State == RadioState.Disabled) state = false;
        }
        return state;
    }

    static readonly Dictionary<RadioKind, Radio> watching=new Dictionary<RadioKind, Radio>();
    static void RadioChanged(Radio radio, object args){
        try {Console.WriteLine("{\"event\":\"radio\"}");} catch(System.IO.IOException){}
    }
    static object RunRadio(string command, int value, bool valid)
    {
        bool? wifi = null;
        bool? bluetooth = null;
        string error = null;
        try {
            if (!valid) return new { wifi, bluetooth, error = "invalid-command" };
            var devices = WaitAsync(Radio.GetRadiosAsync(), 8000);
            foreach(var device in devices){
                Radio last;
                if(watching.TryGetValue(device.Kind,out last)){
                    if(last==device)continue;
                    last.StateChanged-=RadioChanged;
                }
                watching[device.Kind]=device;
                device.StateChanged+=RadioChanged;
            }
            wifi = GetRadioState(devices, RadioKind.WiFi);
            bluetooth = GetRadioState(devices, RadioKind.Bluetooth);

            if (command == "wifi" || command == "bluetooth") {
                RadioKind kind = command == "wifi" ? RadioKind.WiFi : RadioKind.Bluetooth;
                RadioState wanted = value == 1 ? RadioState.On : RadioState.Off;
                var targets = new List<Radio>();
                bool needsChange = false;
                foreach (var device in devices) {
                    if (device.Kind != kind) continue;
                    targets.Add(device);
                    if (device.State != wanted) needsChange = true;
                }
                if (targets.Count == 0) {
                    error = "no-device";
                } else if (needsChange) {
                    // Only an explicit change may display the Windows permission prompt.
                    RadioAccessStatus access = WaitAsync(Radio.RequestAccessAsync(), 15000);
                    if (access != RadioAccessStatus.Allowed) {
                        error = "access-denied";
                    } else {
                        foreach (var device in targets) {
                            if (device.State == wanted) continue;
                            RadioAccessStatus status = WaitAsync(device.SetStateAsync(wanted), 15000);
                            if (status != RadioAccessStatus.Allowed) error = "change-denied";
                        }
                        wifi = GetRadioState(devices, RadioKind.WiFi);
                        bluetooth = GetRadioState(devices, RadioKind.Bluetooth);
                    }
                }
            }
        } catch (TypeLoadException) {
            error = "unavailable";
        } catch (COMException) {
            error = "unavailable";
        } catch (Exception) {
            error = "operation-failed";
        }
        return new { wifi, bluetooth, error };
    }

    static void Audio(string command, int value, out int? volume, out bool? muted)
    {
        volume = null;
        muted = null;
        IMMDeviceEnumerator devices = null;
        IMMDevice device = null;
        object endpoint = null;
        try {
            // Resolve the default multimedia playback device afresh after USB/Bluetooth changes.
            devices = (IMMDeviceEnumerator)new MMDeviceEnumerator();
            devices.GetDefaultAudioEndpoint(0, 1, out device);
            var iid = typeof(IAudioEndpointVolume).GUID;
            device.Activate(ref iid, 23, IntPtr.Zero, out endpoint);
            var audio = (IAudioEndpointVolume)endpoint;
            if (command == "volume") audio.SetMasterVolumeLevelScalar(value / 100f, IntPtr.Zero);
            if (command == "mute") audio.SetMute(value != 0, IntPtr.Zero);
            float scalar;
            bool silence;
            audio.GetMasterVolumeLevelScalar(out scalar);
            volume = (int)Math.Round(scalar * 100.0, MidpointRounding.AwayFromZero);
            audio.GetMute(out silence);
            muted = silence;
        } finally {
            if (endpoint != null) Marshal.ReleaseComObject(endpoint);
            if (device != null) Marshal.ReleaseComObject(device);
            if (devices != null) Marshal.ReleaseComObject(devices);
        }
    }

    static object Run(string line)
    {
        string[] parts = line.Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
        string command = parts.Length == 0 ? "" : parts[0];
        int value = 0;

        if (command == "radios" || command == "wifi" || command == "bluetooth") {
            bool radioValid = (command == "radios" && parts.Length == 1) ||
                ((command == "wifi" || command == "bluetooth") && parts.Length == 2 &&
                int.TryParse(parts[1], NumberStyles.None, CultureInfo.InvariantCulture, out value) &&
                value >= 0 && value <= 1);
            return RunRadio(command, value, radioValid);
        }

        int? volume = null;
        bool? muted = null;
        var errors = new List<string>();
        bool valid = (command == "get" && parts.Length == 1) ||
            ((command == "volume" || command == "mute") && parts.Length == 2 &&
            int.TryParse(parts[1], NumberStyles.None, CultureInfo.InvariantCulture, out value) &&
            value >= 0 && value <= (command == "mute" ? 1 : 100));
        if (!valid) {
            command = "get";
            errors.Add("命令或数值无效");
        }
        try { Audio(command, value, out volume, out muted); }
        catch (Exception e) { errors.Add("音频控制不可用：" + e.Message); }
        return new { volume, muted, error = errors.Count == 0 ? null : string.Join("；", errors) };
    }

    [MTAThread]
    static void Main(string[] args)
    {
        Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
        var json = new JavaScriptSerializer();
        string line;
        Watch watch = args.Length==1 && args[0]=="--watch" ? new Watch() : null;
        if (watch!=null) watch.Bind();
        while ((line = Console.ReadLine()) != null) {
            if (line=="rebind" && watch!=null) {watch.Bind(); line="get";}
            Console.WriteLine(json.Serialize(Run(line)));
        }
        GC.KeepAlive(watch);
    }
}
