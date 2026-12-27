const { parse } = require('cookie');

interface ApiRequest {
  headers: { cookie?: string };
  query: { code?: string; state?: string };
}
interface ApiResponse {
  writeHead(status: number, headers: Record<string, string>): void;
  end(): void;
}

function callback(req: ApiRequest, res: ApiResponse): void {
  const cookies = parse(req.headers.cookie ?? '');
  const state = JSON.parse(Buffer.from(req.query.state ?? 'e30=', 'base64').toString());
  const location: string = state.returnUrl || cookies.lastPage || '/';

  res.writeHead(302, { Location: location });
  res.end();
}

module.exports = callback;
