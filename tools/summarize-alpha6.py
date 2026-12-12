"""Summarize isolated profiler windows. Never writes formal performance records."""
import json,math,re,sys
from pathlib import Path
from collections import defaultdict
from statistics import mean

def scoped(rows):
    """Reject false descendants of recycled parent IDs, including their GPU counters."""
    first={p['IDProcess']:p for p in rows[0]['processes']}
    roots=[p for p in first.values() if p['CreatingProcessID'] not in first]
    if len(roots)!=1:
        raise ValueError('No unique application root')
    root=roots[0]
    result=[]
    for row in rows:
        by_id={p['IDProcess']:p for p in row['processes']}
        current=by_id.get(root['IDProcess'])
        if not current or current['ElapsedTime']!=root['ElapsedTime']:
            raise ValueError('Application exited or PID was recycled')
        included={root['IDProcess']}
        while True:
            before=len(included)
            for child in by_id.values():
                parent=child['CreatingProcessID']
                if parent in included and child['ElapsedTime']>=by_id[parent]['ElapsedTime']:
                    included.add(child['IDProcess'])
            if len(included)==before:
                break
        sample=dict(row,processes=[p for pid,p in by_id.items() if pid in included])
        for field in ('engines','gpuMemory'):
            sample[field]=[v for v in row[field] if int(v['Name'].split('_')[1]) in included]
        result.append(sample)
    return result

def aggregate(rows):
    cpu=[0,0]
    previous={}
    engines={}
    totals=[]
    for row in scoped(rows):
        for proc in row['processes']:
            key=(proc['IDProcess'],proc['ElapsedTime'])
            current=(proc['PercentUserTime'],proc['PercentPrivilegedTime'])
            for i,old in enumerate(previous.get(key,(0,0))):
                cpu[i]+=max(0,current[i]-old)
            previous[key]=current
        usage=defaultdict(float)
        for engine in row['engines']:
            name=engine['Name']
            now,used=engine['Timestamp_Sys100NS'],engine['RunningTime']
            if name in engines:
                start,base=engines[name]
                if now>start:
                    key=re.sub(r'^pid_\d+_|_engtype_.*','',name)
                    usage[key]+=100*max(0,used-base)/(now-start)
            engines[name]=now,used
        mem=[sum(p[k] for p in row['processes'])/1048576 for k in ('WorkingSetPrivate','WorkingSet','PrivateBytes')]
        video=[sum(g[k] for g in row['gpuMemory'])/1048576 for k in ('DedicatedUsage','SharedUsage')]
        totals.append(dict(phase=row['phase'],t=row['t'],count=len(row['processes']),private=mem[0],rss=mem[1],commit=mem[2],
                           user=cpu[0]/10000,kernel=cpu[1]/10000,dedicated=video[0],shared=video[1],gpu=max(usage.values(),default=0)))
    return totals

def summary(rows):
    for phase in ['startup','idle','brightness','volume','wifi','hover','controls','settings','panels','recovery','motion','cycles','all']:
        selected=[s for s in rows if phase==s['phase'] or phase=='all' or
                  (phase=='panels' and s['phase'] in ('volume','brightness','wifi','controls','settings')) or
                  (phase=='startup' and s['phase']=='warm')]
        if not selected: continue
        elapsed=selected[-1]['t']-selected[0]['t']
        def rate(k):
            return (selected[-1][k]-selected[0][k])/elapsed if elapsed>0 else 0
        def peak(k):return max(x[k] for x in selected)
        mem=sorted(x['private'] for x in selected)
        yield dict(phase=phase,n=len(mem),duration=elapsed,processes=peak('count'),p95=mem[math.ceil(.95*len(mem))-1],maximum=mem[-1],
                   workingSet=peak('rss'),privateBytes=peak('commit'),user=rate('user'),kernel=rate('kernel'),cpu=rate('user')+rate('kernel'),
                   gpu=mean(x['gpu'] for x in selected),dedicated=peak('dedicated'),shared=peak('shared'))
if __name__=='__main__':
    for d in sys.argv[1:]:
        folder=Path(d)
        rows=aggregate(json.loads((folder/'raw.json').read_text(encoding='utf-8-sig')))
        data=[{k:round(v,3) if isinstance(v,float) else v for k,v in row.items()} for row in summary(rows)]
        print(folder.name)
        for rec in data:
            print(' '.join(str(v) for v in rec.values()))
        (folder/'summary.json').write_text(json.dumps(data,indent=2))
