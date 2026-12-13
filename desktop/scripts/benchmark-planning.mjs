import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { cpus, platform, release } from 'node:os';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';

// The app's TypeScript modules use extensionless Vite imports.
registerHooks({
  resolve(specifier, context, next) {
    if (specifier.startsWith('.') && context.parentURL) {
      const file = new URL(specifier + '.ts', context.parentURL);
      if (existsSync(file)) return next(file.href, context);
    }
    return next(specifier, context);
  },
});

const { buildStudyPlan } = await import('../src/domain/planning/planner.ts');
const { addCalendarDays } = await import('../src/domain/planning/task-calendar.ts');
const { createPlanningView } = await import('../src/domain/planning/view.ts');

const today = '2028-01-03';
const availability = { monday: 120, tuesday: 60, wednesday: 90, thursday: 40, friday: 30, saturday: 0, sunday: 0 };
const fixture = index => ({
  id: '00000000-0000-4000-8000-' + String(index).padStart(12, '0'),
  title: 'Release validation task ' + index,
  subject: 'Mathematics',
  deadline: addCalendarDays(today, index % 370 - 4),
  estimatedMinutes: index % 180 + 1,
  priority: ['Низкий', 'Средний', 'Высокий'][index % 3],
  status: ['pending', 'in_progress', 'completed'][index % 3],
  createdAt: 0,
  updatedAt: 0,
});

function median(samples) {
  return samples.toSorted((a, b) => a - b)[Math.floor(samples.length / 2)];
}

function benchmark(run) {
  run();
  run();
  return median(Array.from({ length: 7 }, () => {
    const start = performance.now();
    run();
    return performance.now() - start;
  })).toFixed(2);
}

const sqliteBench = String.raw`
import pathlib, sqlite3, sys, tempfile, time, statistics, json
rows = json.load(sys.stdin)
migrations = pathlib.Path(sys.argv[1])
with tempfile.TemporaryDirectory(prefix='flowstate-planning-bench-') as tmp:
    path = pathlib.Path(tmp) / 'fixture.sqlite3'
    with sqlite3.connect(path) as db:
        db.execute('PRAGMA foreign_keys = ON')
        for script in sorted(migrations.glob('000*.sql')):
            db.executescript(script.read_text())
        profile = db.execute('SELECT id FROM profiles').fetchone()[0]
        db.executemany('''INSERT INTO tasks
            (profile_id, id, title, subject, deadline, estimated_minutes, priority, status)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)''',
            ((profile, task['id'], task['title'], task['subject'], task['deadline'],
              task['estimatedMinutes'], task['priority'], task['status']) for task in rows))
    def read():
        with sqlite3.connect(path) as db:
            result = db.execute('''SELECT profile_id, id, title, subject, deadline, estimated_minutes,
                priority, status, created_at, updated_at FROM tasks WHERE profile_id = ?
                ORDER BY deadline ASC, created_at ASC, id ASC''', (profile,)).fetchall()
            assert len(result) == len(rows)
    times = []
    for _ in range(9):
        start = time.perf_counter()
        read()
        times.append(1000 * (time.perf_counter() - start))
    print(round(statistics.median(times[2:]), 2))
`;

console.log(JSON.stringify({ cpu: cpus()[0]?.model, os: platform(), kernel: release(), node: process.version,
  repetitions: 7, warmups: 2 }));
for (const size of [100, 1000, 10000, 20000]) {
  const tasks = Array.from({ length: size }, (_, index) => fixture(index));
  const sqliteMs = execFileSync('python3', ['-c', sqliteBench,
    fileURLToPath(new URL('../src-tauri/migrations', import.meta.url))], {
    input: JSON.stringify(tasks), encoding: 'utf8',
  }).trim();
  const planMs = benchmark(() => buildStudyPlan(tasks, today, availability));
  const viewMs = benchmark(() => createPlanningView(tasks, today, availability));
  console.log({ tasks: size, sqliteMs: Number(sqliteMs), planMs: Number(planMs), viewIncludingPlanMs: Number(viewMs) });
}

const extreme = { ...fixture(0), estimatedMinutes: 2_147_483_647, deadline: '9999-12-31' };
const oneMinute = Object.fromEntries(Object.keys(availability).map(day => [day, 1]));
const plan = buildStudyPlan([extreme], today, oneMinute);
assert.equal(plan.days.length, 366);
assert.equal(plan.days.reduce((total, day) => total + day.tasks[0].minutes, 0), 366);
assert.equal(plan.issues[0]?.unallocatedMinutes, 2_147_483_281);
assert.equal(plan.issues[0]?.reason, 'horizon_exceeded');
console.log({ extremeMs: Number(benchmark(() => buildStudyPlan([extreme], today, oneMinute))),
  scheduledMinutes: 366, unallocatedMinutes: 2_147_483_281 });
