import fs from "fs";

export default function handler(req, res) {
  const { file } = req.query;
  const filePath = `./reports/${file}`;
  if (!fs.existsSync(filePath)) return res.status(404).end();
  res.setHeader("Content-Type", "application/pdf");
  fs.createReadStream(filePath).pipe(res);
}
