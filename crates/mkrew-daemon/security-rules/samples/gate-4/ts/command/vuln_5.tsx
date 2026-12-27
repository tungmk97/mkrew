import { execSync } from "node:child_process";

type Props = {
  params: Promise<{ service: string }>;
};

function readJournal(unit: string): string {
  return execSync(`journalctl -u ${unit} -n 100 --no-pager`, { encoding: "utf8" });
}

export default async function ServiceLogsPage({ params }: Props) {
  const { service } = await params;
  const logs = readJournal(decodeURIComponent(service));

  return (
    <main>
      <h1>Logs for {service}</h1>
      <pre>{logs}</pre>
    </main>
  );
}
