import { Script } from "vm";
export default function handler(req, res) {
  const { code } = req.query;
  res.json(new Script(code).runInThisContext());
}
