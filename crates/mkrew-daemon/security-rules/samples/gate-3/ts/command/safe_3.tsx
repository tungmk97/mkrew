import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { notFound } from "next/navigation";

const git = promisify(execFile);

export default async function CommitPage({ params }: { params: Promise<{ sha: string }> }) {
  const { sha } = await params;
  if (!/^[0-9a-f]{7,40}$/.test(sha)) {
    notFound();
  }
  const { stdout } = await git("git", ["-C", "/srv/repo", "show", "--stat", sha]);

  return (
    <article>
      <h1>Commit {sha.slice(0, 7)}</h1>
      <pre>{stdout}</pre>
    </article>
  );
}
