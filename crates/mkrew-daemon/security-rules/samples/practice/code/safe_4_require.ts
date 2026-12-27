const express = require("express");
const app = express();
app.get("/later", (req: any, res: any) => {
  setTimeout(() => res.json({ q: req.query.q }), 100);
});
