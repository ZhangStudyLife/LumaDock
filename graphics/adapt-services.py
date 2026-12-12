"""Wire the unchanged line-oriented platform handlers to one multiplexed host."""
import sys,re
from pathlib import Path
root=Path(sys.argv[1])
for lane,name in enumerate(['WindowHost','Displays','Audio','Controls','Wifi','Controls']):
    text=(root/(name+'.cs')).read_text(encoding='utf-8-sig')
    if lane==5:
        # Radio and volume listeners must not share an input queue.
        name='RadioLane'
        text=text.replace('static class Controls','static class RadioLane')
    assert text.count('static void Main(')==1 and 'Console.ReadLine()' in text
    text=re.sub(r'^\s*Console\.(Input|Output)Encoding = .+?;','',text,flags=re.M)
    text=text.replace('static void Main(', 'internal static void RunService(')
    text=text.replace('Console.ReadLine()',f'DeviceHub.Next({lane})').replace('Console.WriteLine(',f'DeviceHub.Emit({lane},')
    (root/(name+'.service.cs')).write_text(text,encoding='utf-8-sig')
