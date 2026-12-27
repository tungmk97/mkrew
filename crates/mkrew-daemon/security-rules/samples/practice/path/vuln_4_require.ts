const express = require("express");
const app = express();
const fs = require("fs");
app.post("/save", async (req: any, res: any) => {
  await fs.promises.writeFile("notes/" + req.body.title, req.body.text);
  res.end();
});
