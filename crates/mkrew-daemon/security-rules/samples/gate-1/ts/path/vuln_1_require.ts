const fs = require('fs');
const path = require('path');

interface ApiRequest {
  query: { id?: string };
}
interface ApiResponse {
  status(code: number): ApiResponse;
  json(body: unknown): void;
}

const DRAFTS = path.join(process.cwd(), 'drafts');

function handler(req: ApiRequest, res: ApiResponse): void {
  const file: string = path.join(DRAFTS, `${req.query.id}.json`);
  if (!fs.existsSync(file)) {
    res.status(404).json({ error: 'draft not found' });
    return;
  }
  res.status(200).json(JSON.parse(fs.readFileSync(file, 'utf8')));
}

module.exports = handler;
