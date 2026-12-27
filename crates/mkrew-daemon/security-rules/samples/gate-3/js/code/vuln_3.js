import vm from 'node:vm';

export default function handler(req, res) {
  const { rule, order } = req.body;
  if (typeof rule !== 'string' || rule.length > 500) {
    return res.status(400).json({ error: 'Rule missing or too long' });
  }
  const sandbox = { order, result: false };
  try {
    vm.runInNewContext(`result = Boolean(${rule})`, sandbox, { timeout: 100 });
  } catch {
    return res.status(422).json({ error: 'Rule failed' });
  }
  res.status(200).json({ matches: sandbox.result });
}
