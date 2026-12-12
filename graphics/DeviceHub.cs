using System;
using System.Text;
using System.IO;
using System.Threading;
using System.Collections.Concurrent;

// Each device has its own single-reader FIFO. Route notifications by channel
// too, so an audio callback cannot complete an unrelated display transaction.
internal static class DeviceHub {
    static readonly BlockingCollection<string>[] lanes=new BlockingCollection<string>[6];
    static readonly object output=new object();
    static readonly string[] watch={"--watch"};
    static void Start(int lane) {
        var queue=lanes[lane]=new BlockingCollection<string>(16);
        var thread=new Thread(delegate(){
            try {
                switch(lane){
                    case 0:WindowHost.RunService();break;
                    case 1:Displays.RunService(watch);break;
                    case 2:Audio.RunService();break;
                    case 3:Controls.RunService(watch);break;
                    case 4:Wifi.RunService();break;
                    case 5:RadioLane.RunService(new string[0]);break;
                }
            } catch(Exception){Emit(lane,"{\"event\":\"disconnected\"}");}
        });
        thread.IsBackground=true;
        thread.SetApartmentState(lane==0?ApartmentState.STA:ApartmentState.MTA);
        thread.Start();
    }
    internal static string Next(int lane) {
        string message;
        return lanes[lane].TryTake(out message,Timeout.Infinite) ? message : null;
    }
    internal static void Emit(int lane,string body){
        lock(output)Console.WriteLine(lane+"\t"+body);
    }
    static void Main(){
        Console.InputEncoding=Console.OutputEncoding=new UTF8Encoding(false);
        string line;
        while((line=Console.ReadLine())!=null){
            if(line.Length<3||line[1]!='\t')continue;
            int lane=line[0]-'0';
            if(lane<0||lane>=lanes.Length)continue;
            if(lanes[lane]==null)Start(lane);
            lanes[lane].Add(line.Substring(2));
        }
        foreach(var lane in lanes)if(lane!=null)lane.CompleteAdding();
    }
}
