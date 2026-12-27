const express = require("express");
const app = express();
app.get("/calc", (req: any, res: any) => {
  const text: string = req.query.e;
  res.json({ value: eval("(" + text + ")") });
});
