import { execFileSync } from "node:child_process";
import { notFound } from "next/navigation";

const UNITS = new Set(["nginx", "postgresql", "redis", "worker"]);

type Props = {
  params: Promise<{ service: string }>;
};

export default async function ServiceLogsPage({ params }: Props) {
  const { service } = await params;
  if (!UNITS.has(service)) {
    notFound();
  }
  const logs = execFileSync("journalctl", ["-u", service, "-n", "100", "--no-pager"], {
    encoding: "utf8",
  });

  return (
    <main>
      <h1>Logs for {service}</h1>
      <pre>{logs}</pre>
    </main>
  );
}
