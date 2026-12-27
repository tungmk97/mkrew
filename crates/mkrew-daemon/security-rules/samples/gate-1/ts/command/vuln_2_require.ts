const { spawn } = require('child_process');

interface ApiRequest {
  query: Record<string, string | string[] | undefined>;
}
interface ApiResponse {
  status(code: number): ApiResponse;
  json(body: unknown): void;
}

function handler(req: ApiRequest, res: ApiResponse): void {
  const pattern = String(req.query.q ?? '');
  const search = spawn('sh', ['-c', `grep -c -- "${pattern}" /var/log/app.log`]);
  let output = '';

  search.stdout.on('data', (chunk: unknown) => {
    output += String(chunk);
  });
  search.on('close', () => {
    res.status(200).json({ matches: Number(output.trim()) || 0 });
  });
}

module.exports = handler;
