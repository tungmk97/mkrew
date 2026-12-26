import { execFileSync } from 'node:child_process';
import { notFound } from 'next/navigation';

const BRANCHES = {
  main: 'refs/heads/main',
  staging: 'refs/heads/staging',
  release: 'refs/heads/release',
};

export default async function HistoryPage({ params }) {
  const { branch } = await params;
  if (!Object.hasOwn(BRANCHES, branch)) notFound();

  const log = execFileSync('git', ['-C', '/srv/repo', 'log', '--oneline', '-n', '20', BRANCHES[branch]]);

  return (
    <main>
      <h1>Recent commits</h1>
      <pre>{log.toString()}</pre>
    </main>
  );
}
