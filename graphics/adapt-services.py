"""Wire the unchanged line-oriented platform handlers to one multiplexed host."""
import sys,re
from pathlib import Path
root=Path(sys.argv[1])
for lane,name in enumerate(['WindowHost','Displays','Audio','Controls','Wifi','Controls']):
    text=(root/(name+'.cs')).read_text(encoding='utf-8-sig')
    if name=='Audio':
        # Only one interop type per IID within the shared CLR. RCWs cached on
        # another worker must expose the same vtable and managed interface.
        text=text.replace("    class Enumerator {}", "    internal class Enumerator {}")
        text=re.sub(r"^    (interface I|struct (?:PropertyKey|PropVariant))",r"    internal \1",text,flags=re.M)
        marker="        void GetDevice([MarshalAs(UnmanagedType.LPWStr)]string id, out IDevice device);"
        assert marker in text
        text=text.replace(marker,marker+"""
        void RegisterEndpointNotificationCallback(Controls.IDevicesChanged callback);
        void UnregisterEndpointNotificationCallback(Controls.IDevicesChanged callback);""")
    if name=='Controls':
        a=text.index('    [ComImport')
        b=text.index('    [ComImport, Guid("5CDF2C82')
        text=text[:a]+text[b:]
        text=text.replace("IMMDeviceEnumerator", "global::Audio.IDevices").replace("MMDeviceEnumerator", "global::Audio.Enumerator").replace("IMMDevice ", "global::Audio.IDevice ")
    if lane==5:
        # Radio and volume listeners must not share an input queue.
        name='RadioLane'
        # The radio lane uses the same control assembly. It has no audio watcher.
        text=text.replace('static class Controls','static class RadioLane')
        text=text[:text.index('    [ComVisible(true)')]+text[text.index('    static T WaitAsync'):]
        text=text.replace('IVolumeChanged callback','IntPtr callback')
        text=text.replace('Watch watch = args.Length==1 && args[0]=="--watch" ? new Watch() : null;','')
        text=re.sub(r'^.*(?:watch\.Bind|KeepAlive\(watch).*$','',text,flags=re.M)
    assert text.count('static void Main(')==1 and 'Console.ReadLine()' in text
    text=re.sub(r'^\s*Console\.(Input|Output)Encoding = .+?;','',text,flags=re.M)
    text=text.replace('static void Main(', 'internal static void RunService(')
    text=text.replace('Console.ReadLine()',f'DeviceHub.Next({lane})').replace('Console.WriteLine(',f'DeviceHub.Emit({lane},')
    (root/(name+'.service.cs')).write_text(text,encoding='utf-8-sig')
