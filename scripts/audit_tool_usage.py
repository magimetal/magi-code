"""Read-only audit of local magi-code session records before this audit began.
Outputs aggregate statistics and short AST-tool evidence; no credentials/config reads.
"""
import collections
import datetime
import json
from pathlib import Path
import statistics

ROOT = Path.home() / '.magi-code/sessions'
CUTOFF = '2026-09-14T23:29:56.780400Z'
EXCLUDED = '54e24449-7134-44b8-b0ef-882d29d45371'
calls, results = {}, {}
file_counts = collections.Counter()
session_groups = collections.defaultdict(set)
malformed = duplicates = 0
first_time = CUTOFF
for path in sorted(ROOT.rglob('*.jsonl')):
    if 'summaries' in path.relative_to(ROOT).parts:
        continue
    group = 'child' if 'subagents' in path.relative_to(ROOT).parts else 'parent'
    selected = False
    with path.open() as source:
        for line_no, line in enumerate(source, 1):
            try:
                event = json.loads(line)
            except json.JSONDecodeError:
                malformed += 1
                continue
            sid = event.get('session_id')
            ts = event.get('timestamp', '')
            if sid == EXCLUDED or not ts or ts >= CUTOFF:
                continue
            selected = True
            session_groups[group].add(sid)
            first_time = min(first_time, ts)
            kind = event.get('event_type')
            if kind not in ('tool_call', 'tool_result'):
                continue
            payload = event['payload']
            key = (sid, payload.get('id') if kind == 'tool_call' else payload.get('call_id'))
            target = calls if kind == 'tool_call' else results
            if key in target:
                duplicates += 1
                continue
            target[key] = dict(
                payload=payload, timestamp=ts, sid=sid, group=group,
                project=Path(event.get('session_path') or event.get('cwd') or 'unknown').name,
                cwd=event.get('cwd'), file=str(path.relative_to(ROOT)), line=line_no,
            )
    if selected:
        file_counts[group] += 1

by_tool = collections.defaultdict(list)
sequences = collections.defaultdict(list)
for key, call in calls.items():
    sequences[key[0]].append((key, call))
for sequence in sequences.values():
    sequence.sort(key=lambda item: item[1]['timestamp'])
for key, result in results.items():
    by_tool[result['payload']['result']['tool_name']].append((key, result))
print('SCOPE', json.dumps(dict(start=first_time, cutoff=CUTOFF, files=dict(file_counts),
    sessions={k: len(v) for k, v in session_groups.items()}, calls=len(calls), results=len(results),
    unmatched_calls=len(calls.keys() - results.keys()), unmatched_results=len(results.keys() - calls.keys()),
    duplicates=duplicates, malformed_lines=malformed)))
print('TABLE tool | results | failures | fail_pct | sessions | content_KiB | median_chars')
for tool, entries in sorted(by_tool.items(), key=lambda item: -len(item[1])):
    data = [entry['payload']['result'] for _, entry in entries]
    failed = sum(not row['success'] for row in data)
    content = [row['content'] for row in data]
    print(tool, len(data), failed, round(100 * failed / len(data), 2), len({key[0] for key, _ in entries}),
        round(sum(len(text.encode()) for text in content) / 1024, 1), statistics.median(map(len, content)), sep=' | ')
print('ALL_FAILURES', sum(not r['payload']['result']['success'] for r in results.values()))
print('RESULT_NAME_MISMATCHES', collections.Counter((calls[k]['payload']['name'], r['payload']['result']['tool_name'])
    for k, r in results.items() if k in calls and calls[k]['payload']['name'] != r['payload']['result']['tool_name']))

ast = by_tool['ast_grep']
errors = collections.Counter()
breakdowns = {k: collections.Counter() for k in ('group', 'project', 'day', 'operation', 'hour')}
next_tools = collections.Counter()
retry_targets = collections.defaultdict(list)
fallback = collections.Counter()
empty_successes = partial_successes = useful_successes = 0
success_examples = []
for key, entry in ast:
    result = entry['payload']['result']
    ok = result['success']
    call = calls.get(key, {})
    args = call.get('payload', {}).get('arguments', {})
    if not ok:
        errors[result['content']] += 1
    for dimension in breakdowns:
        value = entry.get(dimension)
        if dimension == 'day': value = entry['timestamp'][:10]
        if dimension == 'hour': value = entry['timestamp'][:13]
        if dimension == 'operation': value = args.get('operation', 'search')
        breakdowns[dimension][(value, ok)] += 1
    target_path = args.get('path') or '.'
    target = Path(target_path)
    if not target.is_absolute(): target = Path(call.get('cwd') or '.') / target
    retry_targets[(key[0], str(target))].append((entry['timestamp'], ok))
    if ok:
        metadata = result.get('metadata') or {}
        empty = metadata.get('symbols_returned', metadata.get('matches_returned', 0)) == 0
        empty_successes += empty
        partial_successes += bool(metadata.get('partial'))
        useful_successes += not empty
        if not empty and len(success_examples) < 3:
            success_examples.append(dict(file=entry['file'], line=entry['line'], operation=args.get('operation'),
                symbols=metadata.get('symbols_returned'), content_chars=len(result['content'])))
        continue
    sequence = sequences.get(key[0], [])
    following = [c for k, c in sequence if c['timestamp'] > entry['timestamp']]
    next_tools[following[0]['payload']['name'] if following else '<none>'] += 1
    found_fallback = False
    for follow in following[:5]:
        name = follow['payload']['name']
        args2 = follow['payload']['arguments']
        if name == 'read':
            found_fallback |= any(target_path in p or str(target) in p for p in args2.get('paths', []))
        if name == 'grep':
            p = args2.get('path') or '.'
            found_fallback |= p == target_path or p == str(target)
    fallback['same_path_read_or_grep_within_next_five_calls'] += found_fallback
    fallback['any_read_or_grep_within_next_five_calls'] += any(c['payload']['name'] in ('read', 'grep') for c in following[:5])
print('AST_ERRORS', dict(errors))
for name, counts in breakdowns.items():
    print('AST_' + name.upper(), sorted((str(k[0]), k[1], v) for k, v in counts.items()))
print('AST_SUCCESSES', dict(total=sum(e['payload']['result']['success'] for _, e in ast), empty=empty_successes,
    partial=partial_successes, nonzero_results=useful_successes, examples=success_examples))
print('AST_NEXT_TOOL_AFTER_FAILURE', dict(next_tools))
print('AST_FALLBACK_PROXIES', dict(fallback))
print('AST_TARGET_REPETITION', dict(
    targets_with_repeated_failures=sum(sum(not ok for _, ok in entries) >= 2 for entries in retry_targets.values()),
    repeat_failures_beyond_first=sum(max(0, sum(not ok for _, ok in entries) - 1) for entries in retry_targets.values()),
    targets_eventually_successful=sum(any(not ok for _, ok in entries) and any(ok for _, ok in entries) for entries in retry_targets.values()),
))
for group in ('parent', 'child'):
    entries = [(k, r) for k, r in results.items() if r['group'] == group]
    ast_entries = [(k, r) for k, r in entries if r['payload']['result']['tool_name'] == 'ast_grep']
    print('GROUP_TOTAL', group, len(entries), 'ast', len(ast_entries), 'ast_failed', sum(not r['payload']['result']['success'] for _, r in ast_entries))
parent_latest = collections.defaultdict(str)
for r in results.values():
    if r['group'] == 'parent': parent_latest[r['sid']] = max(parent_latest[r['sid']], r['timestamp'])
recent = set(sorted(parent_latest, key=parent_latest.get, reverse=True)[:10])
recent_ast = [r for k, r in ast if k[0] in recent]
print('LATEST_TEN_PARENTS_AST', dict(results=len(recent_ast), failed=sum(not r['payload']['result']['success'] for r in recent_ast)))
for project in sorted({r['project'] for r in results.values()}):
    entries = [r for r in results.values() if r['project'] == project]
    print('PROJECT_TOTAL', project, len(entries))
