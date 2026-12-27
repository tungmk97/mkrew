const express = require("express");
const app = express();
app.get("/out", (req: any, res: any) => {
  res.writeHead(302, { Location: req.query.url });
  res.end();
});
