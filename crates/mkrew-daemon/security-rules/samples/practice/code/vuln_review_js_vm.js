import vm from "node:vm";

export default function handler(req, res) {
  const sandbox = { data: req.body.data, result: null };
  vm.createContext(sandbox);
  new vm.Script(req.body.code).runInContext(sandbox, { timeout: 1000 });
  res.json({ result: sandbox.result });
}
