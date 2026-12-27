import { notFound } from "next/navigation";
import { z } from "zod";

type Repo = { id: number; name: string };

export default async function OrgPage({ params }: { params: Promise<{ org: string }> }) {
  const org = z.string().regex(/^[A-Za-z0-9-]{1,39}$/).safeParse((await params).org);
  if (!org.success) notFound();

  const response = await fetch(`https://api.github.com/orgs/${org.data}/repos`, {
    next: { revalidate: 3600 },
  });
  if (!response.ok) notFound();
  const repos: Repo[] = await response.json();

  return (
    <ul>
      {repos.map((repo) => (
        <li key={repo.id}>{repo.name}</li>
      ))}
    </ul>
  );
}
