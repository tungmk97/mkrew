import express from "express";
const app = express();
app.get("/weather", async (req, res) => {
  const url = new URL("https://weather.example.com/v1");
  url.searchParams.set("city", String(req.query.city));
  const answer = await fetch(url);
  res.json(await answer.json());
});
