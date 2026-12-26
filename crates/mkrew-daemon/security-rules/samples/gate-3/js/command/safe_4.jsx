import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const DOMAIN = /^[a-z0-9][a-z0-9-]{0,62}\.(com|net|org|io)$/;

export default async function WhoisPage({ searchParams }) {
  const { domain } = await searchParams;
  if (typeof domain !== 'string' || !DOMAIN.test(domain)) {
    return <p>Enter a domain such as acme.io.</p>;
  }
  const { stdout } = await execFileAsync('whois', [domain]);
  return (
    <section>
      <h1>{domain}</h1>
      <pre>{stdout}</pre>
    </section>
  );
}
