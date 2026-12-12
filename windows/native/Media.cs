using System;
using System.Collections.Generic;
using System.Text;
using System.Globalization;
using System.IO;
using System.Drawing;
using System.Drawing.Imaging;
using Windows.Storage.Streams;
using System.Web.Script.Serialization;
using Windows.Foundation;
using Windows.Media.Control;

internal static class Media
{
    static GlobalSystemMediaTransportControlsSessionManager manager;
    static readonly JavaScriptSerializer Json = new JavaScriptSerializer();

    static T Wait<T>(IAsyncOperation<T> operation)
    {
        var completed = new System.Threading.Tasks.TaskCompletionSource<bool>();
        operation.Completed = (op, status) => completed.TrySetResult(true);
        if (!completed.Task.Wait(3000)) {
            operation.Cancel();
            throw new TimeoutException();
        }
        return operation.GetResults();
    }

    static bool Execute(GlobalSystemMediaTransportControlsSession session,
        GlobalSystemMediaTransportControlsSessionPlaybackInfo info, string action)
    {
        var controls = info.Controls;
        bool playing = info.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing;
        switch (action) {
            case "previous": return controls.IsPreviousEnabled && Wait(session.TrySkipPreviousAsync());
            case "next": return controls.IsNextEnabled && Wait(session.TrySkipNextAsync());
            case "play":
                if (playing) return true;
                if (controls.IsPlayEnabled) return Wait(session.TryPlayAsync());
                break;
            case "pause":
                if (!playing) return true;
                if (controls.IsPauseEnabled) return Wait(session.TryPauseAsync());
                break;
            default: return false;
        }
        return controls.IsPlayPauseToggleEnabled && Wait(session.TryTogglePlayPauseAsync());
    }

    static string Cover(GlobalSystemMediaTransportControlsSessionMediaProperties track)
    {
        if (track.Thumbnail == null) return null;
        using (var stream = Wait(track.Thumbnail.OpenReadAsync())) {
            if (stream.Size == 0 || stream.Size > 12 * 1024 * 1024) return null;
            using (var reader = new DataReader(stream.GetInputStreamAt(0))) {
                uint count = Wait<uint>(reader.LoadAsync((uint)stream.Size));
                if (count != stream.Size) return null;
                var bytes = new byte[count];
                reader.ReadBytes(bytes);
                using (var input = new MemoryStream(bytes))
                using (var image = Image.FromStream(input)) {
                    if ((long)image.Width * image.Height > 40000000) return null;
                    double scale = Math.Min(1.0, 288.0 / Math.Max(image.Width, image.Height));
                    using (var thumb = new Bitmap(image, Math.Max(1, (int)(image.Width * scale)), Math.Max(1, (int)(image.Height * scale))))
                    using (var output = new MemoryStream()) {
                        thumb.Save(output, ImageFormat.Png);
                        return "data:image/png;base64," + Convert.ToBase64String(output.ToArray());
                    }
                }
            }
        }
    }

    static GlobalSystemMediaTransportControlsSession subscribed;
    static readonly System.Threading.Timer timer=new System.Threading.Timer(delegate {
        try { Console.WriteLine("{\"event\":\"media\"}"); }catch(IOException){}
    },null,-1,-1);
    static void Changed(object sender,object args){timer.Change(90,-1);}
    static void Subscribe(GlobalSystemMediaTransportControlsSession next){
        if(subscribed==next)return;
        if(subscribed!=null){
            subscribed.PlaybackInfoChanged-=Changed;
            subscribed.MediaPropertiesChanged-=Changed;
            subscribed.TimelinePropertiesChanged-=Changed;
        }
        subscribed=next;
        if(next!=null){
            next.PlaybackInfoChanged+=Changed;
            next.MediaPropertiesChanged+=Changed;
            next.TimelinePropertiesChanged+=Changed;
        }
    }
    static object Run(string line)
    {
        if(manager==null){
            manager=Wait(GlobalSystemMediaTransportControlsSessionManager.RequestAsync());
            manager.CurrentSessionChanged+=Changed;
        }
        var session = manager.GetCurrentSession();
        Subscribe(session);
        if (session == null) return new { };
        var info = session.GetPlaybackInfo();
        string source = session.SourceAppUserModelId;
        if (line != "status") {
            var command = Json.Deserialize<Dictionary<string,string>>(line);
            if (command["source"] != source) return new { ok = false };
            if (command["action"] == "cover" || command["action"] == "seek") {
                var track = Wait(session.TryGetMediaPropertiesAsync());
                if (command["title"] != (track.Title ?? "") || command["artist"] != (track.Artist ?? "") ||
                    command["album"] != (track.AlbumTitle ?? "")) return new { ok = false };
                if (command["action"] == "cover") return new { cover = Cover(track) };
                if (!info.Controls.IsPlaybackPositionEnabled) return new { ok = false };
                double seconds;
                if (!Double.TryParse(command["seconds"], NumberStyles.Float, CultureInfo.InvariantCulture, out seconds) ||
                    Double.IsNaN(seconds) || Double.IsInfinity(seconds)) return new { ok = false };
                var time = session.GetTimelineProperties();
                var target = time.StartTime + TimeSpan.FromSeconds(seconds);
                if (time.EndTime <= time.StartTime || time.MaxSeekTime <= time.MinSeekTime ||
                    target < time.StartTime || target > time.EndTime || target < time.MinSeekTime || target > time.MaxSeekTime)
                    return new { ok = false };
                return new { ok = Wait(session.TryChangePlaybackPositionAsync(target.Ticks)) };
            }
            return new { ok = Execute(session, info, command["action"]) };
        }
        string title = "", artist = "", album = "";
        try {
            var track = Wait(session.TryGetMediaPropertiesAsync());
            title = track.Title;
            artist = track.Artist;
            album = track.AlbumTitle;
        } catch { /* Some sessions expose transport controls without metadata. */ }
        var c = info.Controls;
        bool playing = info.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing;
        double duration = 0, position = 0, seekMin = 0, seekMax = 0, updatedAt = 0;
        double rate = info.PlaybackRate ?? 1.0;
        try {
            var timeline = session.GetTimelineProperties();
            duration = Math.Max(0, (timeline.EndTime - timeline.StartTime).TotalSeconds);
            position = (timeline.Position - timeline.StartTime).TotalSeconds;
            seekMin = Math.Max(0, (timeline.MinSeekTime - timeline.StartTime).TotalSeconds);
            seekMax = Math.Min(duration, (timeline.MaxSeekTime - timeline.StartTime).TotalSeconds);
            updatedAt = (timeline.LastUpdatedTime.UtcDateTime - new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc)).TotalMilliseconds;
        } catch { /* Live streams may not expose a timeline. */ }
        return new { source, title, artist, album, duration, position, seekMin, seekMax, updatedAt, rate,
            seek = c.IsPlaybackPositionEnabled && seekMax > seekMin, status = info.PlaybackStatus.ToString(), playing, previous = c.IsPreviousEnabled, next = c.IsNextEnabled,
            play = c.IsPlayEnabled || c.IsPlayPauseToggleEnabled, pause = c.IsPauseEnabled || c.IsPlayPauseToggleEnabled };
    }

    static void Main()
    {
        Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
        string line;
        while ((line = Console.ReadLine()) != null) {
            object result;
            try { result = Run(line); }
            catch (Exception) { manager = null; result = new { error = true }; }
            Console.WriteLine(Json.Serialize(result));
        }
    }
}
