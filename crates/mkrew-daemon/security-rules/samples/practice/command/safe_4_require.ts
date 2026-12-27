const express = require("express");
const app = express();
const pattern = /^v(\d+)$/;
app.get("/version", (req: any, res: any) => {
  const found = pattern.exec(req.query.v);
  res.json({ major: found && found[1] });
});
