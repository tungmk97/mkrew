import fs from "fs";
import path from "path";

export default function handler(req, res) {
  const file = path.basename(String(req.query.file));
  fs.createReadStream(path.join("./reports", file)).pipe(res);
}
