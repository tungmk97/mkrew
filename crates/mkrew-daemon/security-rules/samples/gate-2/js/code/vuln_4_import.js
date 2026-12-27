import vm from 'node:vm';

const helpers = {
  upper: (value) => String(value).toUpperCase(),
  money: (value) => `$${Number(value).toFixed(2)}`,
};

export default function handler(req, res) {
  if (req.method !== 'POST') {
    return res.status(405).end();
  }
  const { template, data } = req.body;
  const context = vm.createContext({ ...helpers, data });
  const script = new vm.Script('`' + template + '`');
  const output = script.runInContext(context, { timeout: 100 });
  res.status(200).json({ output });
}
