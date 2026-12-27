import { exec } from 'node:child_process';
import { promisify } from 'node:util';

const execAsync = promisify(exec);
const SUPPORTED_TLDS = new Set(['com', 'net', 'org', 'io']);

export default async function WhoisPage({ searchParams }) {
  const { name, tld = 'com' } = await searchParams;
  if (!name) return <p>Enter a domain to look up.</p>;
  if (!SUPPORTED_TLDS.has(tld)) return <p>Unsupported extension.</p>;

  const { stdout } = await execAsync(`whois ${name}.${tld}`);

  return (
    <section>
      <h1>Registration record</h1>
      <pre>{stdout}</pre>
    </section>
  );
}
