import { execSync } from 'node:child_process';

function lastCommits(branch) {
  const raw = execSync(`git -C /srv/repo log --oneline -n 20 ${branch}`);
  return raw.toString().trim().split('\n');
}

export default async function HistoryPage({ params }) {
  const { branch } = await params;
  const commits = lastCommits(decodeURIComponent(branch));

  return (
    <main>
      <h1>Recent commits</h1>
      <ul>
        {commits.map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
    </main>
  );
}
