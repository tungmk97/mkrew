const vm = require('vm');

interface ApiRequest {
  body: { rule: string; event: Record<string, unknown> };
}
interface ApiResponse {
  status(code: number): ApiResponse;
  json(body: unknown): void;
}

function handler(req: ApiRequest, res: ApiResponse): void {
  const { rule, event } = req.body;
  const script = new vm.Script(rule, { filename: 'alert-rule.js' });
  const triggered = Boolean(script.runInNewContext({ event }, { timeout: 100 }));

  res.status(200).json({ triggered });
}

module.exports = handler;
