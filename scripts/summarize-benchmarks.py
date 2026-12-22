"""Summarize sampler CSV; use provider timestamps for CPU percentages."""
import csv
import json
import math
from collections import defaultdict
from pathlib import Path
import statistics
import sys

source = Path(sys.argv[1])
rows = list(csv.DictReader(source.open(encoding='utf-8-sig')))
if not rows:
    raise SystemExit('No process samples found')
fields = ('PrivateBytes', 'PrivateWorkingSetBytes', 'WorkingSetBytes', 'Handles', 'Threads')

def spread(values):
    values = sorted(values)
    return dict(min=values[0], median=statistics.median(values),
                p95=values[max(0, math.ceil(len(values) * .95) - 1)], max=values[-1])

def summarize(records):
    if not records:
        return None
    cpu = []
    for a, b in zip(records, records[1:]):
        dt = (int(b['CounterTimestamp']) - int(a['CounterTimestamp'])) / 1e7
        delta = float(b['CpuSeconds']) - float(a['CpuSeconds'])
        if dt > 0 and delta >= 0:
            cpu.append(100 * delta / dt)
    first, last = records[0], records[-1]
    dt = (int(last['CounterTimestamp']) - int(first['CounterTimestamp'])) / 1e7
    delta = float(last['CpuSeconds']) - float(first['CpuSeconds'])
    result = {name: spread([int(r[name]) for r in records]) for name in fields}
    result.update(samples=len(records), wallSeconds=dt, cpuSeconds=delta,
                  meanCpuPercentOneCore=100 * delta / dt if dt else None,
                  intervalCpuPercentOneCore=spread(cpu) if cpu else None)
    return result

by_process = defaultdict(list)
by_sequence = defaultdict(list)
for row in rows:
    by_process[f'{row["ProcessName"]}:{row["Pid"]}'].append(row)
    by_sequence[int(row['Sequence'])].append(row)
aggregate = []
expected = len(by_process)
for seq in sorted(by_sequence):
    group = by_sequence[seq]
    if len(group) != expected:
        continue
    row = {name: sum(int(x[name]) for x in group) for name in fields}
    row.update(CpuSeconds=sum(float(x['CpuSeconds']) for x in group),
               CounterTimestamp=group[0]['CounterTimestamp'],
               ElapsedSeconds=group[0]['ElapsedSeconds'])
    aggregate.append(row)
if not aggregate:
    print('No complete snapshots: no sample contains every observed process identity', file=sys.stderr)
result = dict(firstUtc=rows[0]['Utc'], lastUtc=rows[-1]['Utc'],
              processIdentities=list(by_process),
              perProcess={name: summarize(group) for name, group in by_process.items()},
              aggregate=summarize(aggregate),
              settledAggregate=summarize([r for r in aggregate if float(r['ElapsedSeconds']) >= 60]),
              counterQueryMilliseconds=spread([float(g[0]['CounterQueryMilliseconds']) for g in by_sequence.values()]))
print(json.dumps(result, indent=2))
