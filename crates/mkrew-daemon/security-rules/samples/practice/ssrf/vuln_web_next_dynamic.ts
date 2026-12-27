export async function GET(req: Request, { params }: { params: Promise<{ host: string }> }) {
  const { host } = await params;
  return fetch(`https://${host}/status`);
}
