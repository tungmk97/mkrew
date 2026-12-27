import { exec } from "node:child_process";
import { promisify } from "node:util";

const execAsync = promisify(exec);

interface PageProps {
  params: Promise<{ branch: string }>;
}

export default async function BranchHistoryPage({ params }: PageProps) {
  const { branch } = await params;
  const name = decodeURIComponent(branch);
  const { stdout } = await execAsync(`git -C /srv/repo log --oneline -n 20 ${name}`);

  return (
    <section>
      <h1>History for {name}</h1>
      <pre>{stdout}</pre>
    </section>
  );
}
