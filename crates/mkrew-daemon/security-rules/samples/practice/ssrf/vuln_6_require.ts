const express = require("express");
const app = express();
const BASE_URL = "https://api.example.com";
app.get("/proxy", async (req: any, res: any) => {
  const answer = await fetch(BASE_URL + req.query.path);
  res.json(await answer.json());
});
