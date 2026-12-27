const express = require("express");
const app = express();
const fs = require("fs");
const FILES: Record<string, string> = { a: "a.txt", b: "b.txt" };
app.post("/save", (req: any, res: any) => {
  const target = FILES[req.body.key];
  fs.writeFile(target, req.body.text, () => res.end());
});
