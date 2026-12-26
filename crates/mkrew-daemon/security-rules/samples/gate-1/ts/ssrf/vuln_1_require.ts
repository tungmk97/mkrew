const axios = require('axios');

interface ApiRequest {
  body: { feedUrl: string };
}
interface ApiResponse {
  status(code: number): ApiResponse;
  json(body: unknown): void;
}

async function handler(req: ApiRequest, res: ApiResponse): Promise<void> {
  const { feedUrl } = req.body;
  if (!feedUrl.startsWith('http')) {
    res.status(400).json({ error: 'feed must be an http address' });
    return;
  }
  const feed = await axios({ url: feedUrl, method: 'get', responseType: 'text' });
  res.status(200).json({ entries: (feed.data.match(/<item>/g) ?? []).length });
}

module.exports = handler;
